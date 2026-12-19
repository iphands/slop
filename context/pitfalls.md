# Programming Pitfalls and Lessons Learned

This document captures bugs, gotchas, and anti-patterns discovered while building software in this repository, along with guidance on how to avoid them.

## Streaming Response Delta Calculation in Proxies

### The Problem
When building a streaming HTTP proxy that fixes malformed JSON responses chunk-by-chunk, naively sending the "fixed" complete JSON to the client will corrupt their accumulated result, creating duplicate or malformed fields.

### Description (200 words)
In streaming APIs (SSE/Server-Sent Events), clients accumulate delta strings from each chunk to build the complete response. When a proxy intercepts the stream to fix malformed content (e.g., duplicate fields, broken JSON syntax), it must send a **completion delta** that completes what the client has already accumulated - NOT the full fixed JSON.

The bug manifests when the proxy detects malformed content spanning multiple chunks. After fixing the accumulated JSON, the proxy needs to calculate "what has the client already received?" to determine "what delta should I send to complete it validly?"

Using simple string matching like `accumulated.ends_with(current_chunk)` fails in real-world scenarios due to:
- JSON escaping differences (e.g., `\n` vs `\\n` after parse/serialize round-trips)
- UTF-8 multi-byte character boundaries
- Whitespace normalization
- Partial string overlaps

When the string matching fails, a naive fallback of `already_sent = ""` causes the proxy to assume "nothing was sent yet" and send the FULL fixed JSON. The client then appends this to what it already has, creating duplicate fields:

```
Client has: {"content":"...","filePath":"/path1",
Proxy sends: {"content":"...","filePath":"/path1"}  [FULL JSON - BUG!]
Client gets: {"content":"...","filePath":"/path1",{"content":"...","filePath":"/path1"}  [INVALID!]
```

### How to Avoid (200 words)
**Principle**: When modifying streaming responses, always work with deltas, never full content.

**Solution Pattern**:
1. **Track state carefully**: Maintain accurate bookkeeping of what was sent to the client
   - Use byte/character position tracking instead of string matching when possible
   - Store cumulative state in a dedicated accumulator structure

2. **Robust delta calculation**:
   ```rust
   // GOOD: Try multiple matching strategies
   let already_sent_len = if accumulated.ends_with(current_chunk) {
       accumulated.len() - current_chunk.len()
   } else if let Some(pos) = accumulated.rfind(current_chunk) {
       pos  // Fallback to last occurrence
   } else {
       // CRITICAL: Don't assume nothing was sent!
       // Send a safe completion instead
       tracing::warn!("Delta calc failed - using safe fallback");
       accumulated.len()  // Treat as "send minimal completion"
   };
   ```

3. **Safe fallback behavior**:
   - If delta calculation is uncertain, send a **minimal safe completion** (e.g., `}` to close JSON)
   - Never send full fixed content when you're unsure what the client has
   - Log warnings when fallback is used for debugging

4. **Test with realistic scenarios**:
   - Test with escaped characters (`\n`, `\"`, Unicode)
   - Test with JSON round-tripping (parse → serialize changes formatting)
   - Test with multi-byte UTF-8 characters
   - Verify client-side accumulation produces valid result

5. **Defensive completions**: When you must send a completion but state is uncertain, prefer sending a dummy field that consumes trailing punctuation (e.g., `"_":null}`) over risking invalid JSON.

### Sources
- llama-proxy: `src/fixes/toolcall_bad_filepath_fix.rs` (function: `apply_stream_with_accumulation_default`)
- llama-proxy: `src/proxy/streaming.rs` (SSE stream processing and fix application)
- Git commit: 2be7f3a "Still fighting the filePath fix" (historical context of the bug)

## Trait Method Overriding with Multiple Signatures

### The Problem
When a Rust trait provides multiple method variants with default implementations (e.g., one with extra parameters, one without), you must override ALL variants that are actually called in production, not just the one you think is "most specific".

### Description (200 words)
In llama-proxy, the `ResponseFix` trait defines two methods for streaming with accumulation:
- `apply_stream_with_accumulation(chunk, request, accumulator)` - with request context
- `apply_stream_with_accumulation_default(chunk, accumulator)` - without request context

Both have default implementations that delegate to other methods but **ignore the accumulator**. The `ToolcallBadFilepathFix` initially only overrode the `_default` variant, assuming it would handle both cases.

**The bug**: In production, when `request_json` is successfully parsed (which it always is for valid requests), the registry calls the WITH-request variant. Since that wasn't overridden, it used the trait default which called `apply_stream_with_context()`, completely bypassing the accumulation logic. The fix never ran, and duplicate filePath bugs went undetected.

This is subtle because:
- Unit tests called the override directly, so they passed
- Logging showed "Fix did not apply" for every chunk, but no clear error
- The override method existed and was syntactically correct
- Dynamic dispatch worked fine - it correctly called the trait default!

The fix appeared to work in tests but failed in production because tests explicitly called the overridden method, while production code path used the non-overridden variant.

### How to Avoid (200 words)
**Principle**: When overriding trait methods, audit ALL call sites to understand which variant is actually invoked in production.

**Solution Pattern**:
1. **Identify all call sites**: Use `grep` or IDE "find usages" to see which trait methods are called
   ```bash
   grep -r "apply_stream_with_accumulation" src/
   ```

2. **Override all production variants**: If a trait has multiple method signatures, override the ones that are actually called:
   ```rust
   impl MyTrait for MyType {
       // Override the WITH-parameter variant (called in production)
       fn method_with_param(&self, chunk: Value, param: &Param) -> Result {
           self.method_without_param(chunk)  // Delegate if param unused
       }

       // Override the WITHOUT-parameter variant (called in tests)
       fn method_without_param(&self, chunk: Value) -> Result {
           // Core logic here
       }
   }
   ```

3. **Add diagnostic logging**: When debugging "why isn't my override called?", add entry logging:
   ```rust
   fn my_override(&self, ...) {
       tracing::debug!("OVERRIDE CALLED - MyType.my_override");
       // ... rest of logic
   }
   ```
   If you never see this log in production, the override isn't being called.

4. **Test the actual code path**: Unit tests that directly call methods may pass while integration tests fail. Test through the same entry point as production (e.g., HTTP request → handler → registry → fix).

5. **Check trait defaults**: When a trait has default implementations that delegate, verify your override actually interrupts the delegation chain at the right point.

### Sources
- llama-proxy: `src/fixes/mod.rs` (lines 181-198: trait defaults that bypass accumulator)
- llama-proxy: `src/fixes/toolcall_bad_filepath_fix.rs` (fix that initially only overrode one variant)
- llama-proxy: `src/proxy/streaming.rs` (line 145: calls the WITH-request variant in production)

## Discovering API Types Reactively Instead of Proactively

### The Problem
When building format converters or API proxies, discovering content/message types **reactively** (only when hitting errors) leads to incomplete type coverage, production parsing failures, and multiple fix cycles for the same root cause. This pattern creates technical debt and user-facing errors that could be prevented with upfront research.

### Description
In llama-proxy, we initially implemented Anthropic content block types incrementally as we encountered them:

1. **Initial implementation**: Only `text` and `thinking` content blocks
2. **Hit parsing error**: Backend sent `tool_use` block we didn't handle
3. **Debug session**: Discover `tool_use` exists, add to enum
4. **Fix and deploy**: Parsing works again
5. **Later**: Hit same error with `tool_result` blocks
6. **Repeat cycle**: Add `tool_result`, fix parsing
7. **Potential future**: Will hit errors if backend sends `image` blocks (llama.cpp supports this but proxy doesn't)

This reactive approach causes:
- **Production errors**: Legitimate backend responses fail to parse ("unknown variant `tool_use`")
- **User friction**: Features break when backends evolve or use uncommon types
- **Wasted effort**: Multiple debugging sessions for the same root issue
- **Incomplete coverage**: Missing types only discovered when users hit specific code paths
- **False confidence**: Tests pass, but only cover types we've encountered

The **root cause** is treating API integration as "implement what we see right now" rather than "implement the complete specification". We were parsing incrementally based on observed traffic instead of consulting authoritative sources (official SDKs, documentation, backend source code).

### How to Avoid
**Principle**: Research ALL possible types/variants BEFORE implementing parsers, converters, or API clients.

**Solution Pattern**:

1. **Consult authoritative sources first**:
   ```bash
   # Check official SDK for complete type list
   cd vendor/anthropic-sdk-python
   grep -r "class.*Block" src/

   # Check backend source for what it actually sends
   cd vendor/llama.cpp
   grep -r "content_block.*type" tools/server/

   # Read official API docs
   curl https://api.anthropic.com/docs/messages
   ```

2. **Document complete type catalogs**:
   - Create `context/<api_name>_api.md` with ALL types (even if not implementing yet)
   - List what backend supports vs. what official API supports
   - Note which types you're implementing vs. deferring

3. **Implement all types together**:
   ```rust
   // GOOD: Complete enum from research
   #[derive(Deserialize)]
   #[serde(tag = "type")]
   enum AnthropicContentBlock {
       #[serde(rename = "text")]
       Text { text: String },
       #[serde(rename = "thinking")]
       Thinking { thinking: String, signature: Option<String> },
       #[serde(rename = "tool_use")]
       ToolUse { id: String, name: String, input: Value },
       #[serde(rename = "tool_result")]
       ToolResult { tool_use_id: String, content: String },
       #[serde(rename = "image")]  // Even if not handling yet
       Image { source: ImageSource },
       // ... other types from spec
   }

   // BAD: Only implementing what we've seen
   enum AnthropicContentBlock {
       Text { text: String },
       // We'll add more when we hit errors...
   }
   ```

4. **Handle unimplemented types gracefully**:
   ```rust
   match content_block {
       ContentBlock::Text { .. } => handle_text(),
       ContentBlock::Thinking { .. } => handle_thinking(),
       ContentBlock::ToolUse { .. } => handle_tool_use(),
       ContentBlock::Image { .. } => {
           tracing::warn!("Image blocks not yet supported, skipping");
           Ok(())  // Don't crash
       }
       _ => {
           tracing::error!("Unknown content block type");
           Err(Error::UnsupportedContentBlock)
       }
   }
   ```

5. **Create comprehensive documentation**:
   - `context/<api>_complete_types.md` - All official types
   - `context/<backend>_supported_types.md` - What backend actually sends
   - `context/<formats>_mapping.md` - Conversion possibilities/limitations

6. **Test with all known types**:
   ```rust
   #[test]
   fn test_parse_all_content_block_types() {
       // Even if we don't handle them, ensure we can parse
       let blocks = vec![
           r#"{"type":"text","text":"hi"}"#,
           r#"{"type":"thinking","thinking":"..."}"#,
           r#"{"type":"tool_use","id":"x","name":"y","input":{}}"#,
           r#"{"type":"tool_result","tool_use_id":"x","content":"z"}"#,
           r#"{"type":"image","source":{"type":"url","url":"..."}}"#,
           // Test ALL types, even unimplemented ones
       ];

       for block_json in blocks {
           let result = serde_json::from_str::<ContentBlock>(block_json);
           // Should parse without error (even if handling is TODO)
           assert!(result.is_ok(), "Failed to parse: {}", block_json);
       }
   }
   ```

**Proactive Research Checklist**:
- [ ] Read official API documentation
- [ ] Clone and search official SDK source code
- [ ] Check backend/server source for what it actually sends
- [ ] Document complete type catalog before coding
- [ ] Implement all known types (even if handlers are stubs)
- [ ] Test parsing all documented types
- [ ] Log warnings for unimplemented types instead of crashing

### Sources
- llama-proxy: `src/api/openai.rs` - Initially missing `tool_use`, `tool_result`, still missing `image`
- llama-proxy: Multiple commits incrementally adding content block types after hitting errors
- Created comprehensive documentation: `context/anthropic_api.md`, `context/llama_cpp_supported_types.md`, `context/openai_anthropic_mapping.md`

## UTF-8 Char Boundary Panics When Byte-Slicing Strings

### The Problem
Rust panics with `byte index N is not a char boundary` when you slice a `&str` at a byte offset that falls inside a multi-byte UTF-8 character (e.g., emoji = 4 bytes, accented chars = 2 bytes).

### Description
In llama-proxy's `chunk_text()` function, text was split into fixed-size chunks using byte arithmetic: `end = start + max_size`. When the calculated `end` landed inside an emoji (e.g., 💡 is 4 bytes, offset 50 lands at byte 2 of the emoji at bytes 48..52), the slice `text[start..end]` panicked. The function was documented as splitting on "chars" but worked with byte offsets — a hidden mismatch. The bug only surfaced in production when LLM responses contained emojis, since unit tests used ASCII-only text.

Additionally, `rfind()` returns a byte offset; using `i + 1` to advance past the found whitespace char is wrong for multi-byte spaces (U+00A0 no-break space = 2 bytes, U+2009 thin space = 3 bytes).

### How to Avoid
1. **Never slice `&str` at raw byte offsets from arithmetic.** Always verify with `str::is_char_boundary()` first.
2. Use a `floor_char_boundary` helper to walk back to the nearest valid boundary:
   ```rust
   fn floor_char_boundary(s: &str, index: usize) -> usize {
       if index >= s.len() { return s.len(); }
       let mut i = index;
       while i > 0 && !s.is_char_boundary(i) { i -= 1; }
       i
   }
   ```
3. When finding whitespace with `rfind`, use `char_indices().rev()` and advance by `c.len_utf8()` instead of `+ 1`.
4. **Test with emoji-heavy strings** — they are the most common multi-byte content in LLM output.

### Sources
- llama-proxy: `src/proxy/synthesis.rs` (`chunk_text` function)

# q2repro server rejects yquake2 clients: "Unsupported protocol 2"
q2repro (Paril's Q2PRO/re-release fork) uses the `q2proto` library, which
abstracts multiple wire protocols behind an enum: `Q2P_PROTOCOL_VANILLA=2`
(wire protocol 34, what yquake2/original Q2 speak), `R1Q2=3`, `Q2PRO=4`,
`Q2REPRO=8`, `KEX=10`. The server has a COMPILE-TIME allow-list in
`src/server/main.c`:
`static const q2proto_protocol_t q2repro_accepted_protocols[] = {Q2P_PROTOCOL_Q2REPRO};`
It accepts ONLY its own Q2REPRO protocol. A yquake2 client connects with
vanilla (34), `q2proto_parse_connect()` returns `Q2P_ERR_PROTOCOL_NOT_SUPPORTED`,
and the server prints `Unsupported protocol %d.` where `%d` is the q2proto ENUM
value (2 = VANILLA), NOT the wire number 34 — which is why the message says "2".
There is no cvar for this; it's hardcoded.

### How to avoid / fix
- To serve vanilla clients (yquake2, original Q2, most source ports), either run
  a yquake2/vanilla server, OR patch the allow-list to add the protocols you
  want, e.g. `{Q2P_PROTOCOL_Q2REPRO, Q2P_PROTOCOL_Q2PRO, Q2P_PROTOCOL_R1Q2,
  Q2P_PROTOCOL_VANILLA}`. q2proto ships full SERVER-side impls for all of these
  (`q2proto_proto_vanilla.c`, `_r1q2.c`, `_q2pro.c`), so widening works — but the
  re-release game's extended content (big maps, extended indices) may not fully
  represent over vanilla. The same list also feeds the challenge advertisement
  (`q2proto_get_challenge_extras`, main.c ~619), so widening it is consistent.
- Remember q2proto's "protocol N" in errors is the enum ordinal, not the wire
  protocol version.

### Sources
- qcontainer: vendor/q2repro/src/server/main.c (`q2repro_accepted_protocols`, `SVC_DirectConnect`)
- qcontainer: vendor/q2repro/q2proto/inc/q2proto/q2proto_protocol.h (enum)
- qcontainer: vendor/yquake2/src/common/header/common.h (`PROTOCOL_VERSION 34`)

# yquake2 server lockup on "status" with long player names (unsigned underflow)
In yquake2 `SV_Status_f` (src/server/sv_cmd.c), the column-padding width `l` is
declared `size_t` (unsigned). For each connected client it computes
`l = 16 - strlen(cl->name);` then `for (j = 0; j < l; j++) Com_Printf(" ");`
(and `l = 22 - strlen(s);` for the address). If a player's name is longer than
16 chars, the subtraction underflows to ~2^64; `j` (int) is promoted to size_t
in the comparison, so the loop iterates astronomically -> the server's main
thread hangs and the WHOLE server locks up (not a crash). Reachable via console
or `rcon status`. It's a regression from vanilla id Quake II, where `l` was
`int` (result goes negative, loop is skipped). Symptom looked player-count
related ("~24 players") but the real trigger is ANY single name > 16 chars,
which just becomes likely as the lobby fills.

### How to avoid
- Never subtract `strlen()` (size_t) into an unsigned and then loop `int < that`.
  Keep padding widths signed: `int l = 16 - (int)strlen(name);` so a too-long
  string yields a negative width and the loop is skipped. Watch for size_t vs
  int mismatches in any `for (int j; j < unsigned; j++)` padding loop.
- Fixed in qcontainer via patches/yquake/0001-fix-status-name-padding-underflow.patch
  (applied at image build time), since the yquake flavor tracks upstream tags.

### Sources
- qcontainer: vendor/yquake2/src/server/sv_cmd.c (`SV_Status_f`)

# Quake 2 rcon replies are multi-datagram — a single recv() truncates "status" (~18 players)
A large `rcon status` response does NOT arrive in one UDP datagram. The server
redirects console output through `Com_BeginRedirect`/`SV_FlushRedirect` into a
fixed buffer `sv_outputbuf` sized `SV_OUTPUTBUF_LENGTH` (yquake2: `MAX_MSGLEN-16`
= 1384 bytes; q2repro: `MAX_PACKETLEN_DEFAULT-16`). Whenever the next line would
overflow that buffer, the current buffer is flushed as its OWN connectionless
packet — `\xff\xff\xff\xff` + `print\n<chunk>` — and reset (clientserver.c:
`if ((msgLen + strlen(rd_buffer)) > (rd_buffersize-1)) rd_flush(...)`). So the
full reply is several separate datagrams, each with its own 0xFFFFFFFF prefix and
leading `print\n`.

A client that calls `recv()` exactly once reads only the FIRST datagram and
silently drops the rest. The first ~1384 bytes = the header block + about the
first 18 player rows (~65 bytes/row), which presents as a hard "only 18 players"
ceiling even though the parser and UI are unbounded. The recv buffer size (e.g.
4096) is irrelevant — a single UDP recv returns exactly one datagram regardless.

### How to avoid
- Read rcon replies in a LOOP: full timeout on the first datagram, then a short
  idle timeout (~250ms) on subsequent ones; when the idle timeout elapses with no
  data, the reply is complete (normal end, not an error). Strip the 4-byte OOB
  prefix and a leading `print\n` from EACH packet, then concatenate. Cap the loop
  (packet count / total bytes) as a backstop. These OOB print packets carry no
  sequence numbers, so arrival order is all you get (fine on a LAN). TCP rcon is a
  stream and needs the same loop-until-EOF/idle treatment.

### Sources
- qctrl: crates/rcon/src/lib.rs (`execute_udp`, `execute_tcp`)
- qctrl: vendor/yquake2/src/common/clientserver.c (`Com_VPrintf` redirect flush)
- qctrl: vendor/yquake2/src/server/sv_send.c (`SV_FlushRedirect`)

# Empty sv_maplist kills a Quake 2 server on `maps/.bsp`

When a deathmatch match ends (fraglimit/timelimit), the game's `EndDMLevel` picks the
next map from the **`sv_maplist`** cvar. If `sv_maplist` is empty, some game builds
resolve the next map to the *empty string* and issue `gamemap ""` → `ERROR: Couldn't
load maps/.bsp` → `ShutdownGame`. The server process dies with no rcon `map` line in
the console, so it looks like a spontaneous crash rather than a command someone sent.
Two things hide this for months: `sv_maplist` is normally empty and *nothing ever ends
a match* on an all-bot server (leaving intermission needs a client to hold a button),
so the fatal path is only reached once bots learn to press ATTACK at intermission.

How to avoid: treat `sv_maplist` as **server state that resets on every server
restart**, not as config you push once. A controller that pushes it at its own startup
(or on rotation edits) silently loses the protection the moment the *game server*
restarts. Poll the cvar (`rcon sv_maplist` → `"sv_maplist" is "q2dm1 q2dm2"`) on an
interval and re-push on drift — check-then-push, never blind-push, because rcon flood
protection answers `Bad rcon_password` when throttled. Never push an empty list (that
re-arms the crash), and never push on an unparseable reply (that hammers a server
that's already unhappy). Independently, reject `map`/`gamemap` with a blank argument
at every layer that can emit rcon, and never build an implicit `map $current` restart
from a status field that may be empty/unknown.

## Sources
- qctrl: `crates/api/src/main.rs` (`spawn_sv_maplist_watchdog`, `validate_rcon_command`)
- qctrl: `frontend/src/lib/applyLogic.ts` (`buildApplyCommands`)
- qbots: Plan 64 (bots pressing ATTACK at intermission surfaced the latent crash)

# Quake 2 intermission never ends by itself — rotation cannot live in a client

When a Q2 deathmatch match ends, `CheckDMRules` → `EndDMLevel` → `BeginIntermission` parks
the server, and `CheckDMRules` then returns at the top forever after. The **only** writer of
`level.exitintermission` reachable in deathmatch is `ClientThink`
(`yquake2 game/player/client.c:2122`): it needs a *connected client* to send `BUTTON_ANY`
(attack/use) at least 5 s in. There is no timeout, no max intermission length, no
"empty server → advance" case. `G_RunFrame` calls `ExitLevel` only if that flag is set. So an
empty or idle server hits the timelimit and **sits in intermission indefinitely**.

The trap is believing `sv_maplist` is a fallback. It is not. It only decides *which* map the
changelevel points at (`g_main.c:236-279`); it does nothing to make the exit **fire**. qctrl
carried a comment claiming "losing the race is benign, sv_maplist is kept in sync, so the
server's own rotation lands on the right map" — the premise was false, and every code path
that "deferred to the server's rotation" was really deferring to a deadlock.

This hides for a long time because *something* usually presses a button: a human player, or a
bot taught to press ATTACK at intermission. It only surfaces on an unattended server.

How to avoid: an external controller must **own** map advancement, and own it somewhere that
runs headless. qctrl originally drove rotation from a React hook, so rotation silently became
a property of having a browser tab open — the map would not advance until someone loaded the
frontend, which looked like "the UI pokes the server awake." Put the timer in the daemon,
trigger a few seconds *before* the timelimit so intermission never starts, and keep a rescue
trigger for the case where you cannot know the elapsed time (e.g. the controller restarted
mid-map) — otherwise that state has no way out.

## Sources
- qctrl: `crates/api/src/rotator.rs` (`decide`, `select_next`), `crates/api/src/main.rs` (`spawn_rotator`)
- qctrl: vendor/yquake2 `src/game/g_main.c` (`CheckDMRules`, `EndDMLevel`, `ExitLevel`)
- qctrl: vendor/yquake2 `src/game/player/client.c` (`ClientThink`, the BUTTON_ANY gate)
- qbots: Plan 64 (bots pressing ATTACK at intermission — the other way to unstick it)

# Silent SIGSEGV toolchains: per-env node_modules, node 24 + vite, vitest/vite major skew

A frontend where `npm run test`, `npm run build` and even `npm ci` all exit 139 with
**zero output** looks like one catastrophic break; it was three unrelated ones (qctrl):

1. **node 24 + vite**: Gentoo's system node 24.14 segfaults inside vite. Nothing is
   printed because piped stdout is block-buffered and the buffer dies with the process.
   Node 22 runs the same tree clean. Suspect the node binary before the project when a
   crash produces no output at all — and re-run without a pipe to recover the message.
2. **Per-env `node_modules.<env>` trees** (a symlink swap so host and container never
   share native binaries) defeat every tool's built-in `node_modules` ignore, which
   matches the *name*, not the symlink target. vitest then collects dependency test
   files (zod ships 185 locale suites); eslint lints the dependency tree and dies on the
   first package with its own config. Fix: explicit `node_modules*` ignores in
   `vitest.config.ts` and `eslint.config.js`.
3. **vitest/vite major skew**: vitest 2 supports vite ≤5. Under vite 8 it starts, finds
   the files, and reports "No test suite found" for every one — a green-looking runner
   that tests nothing. Keep the vitest major peer-matched to vite.

Lesson: a test suite nobody can run rots. All three broke while the repo looked healthy
because CI for the frontend was never actually executing.

## Sources
- qctrl: `justfile` (`_nm`, `fe-node-check`), `frontend/vitest.config.ts`, `frontend/eslint.config.js`

# Quake 2 rcon strips quotes: a value with spaces can never be `set` remotely

`rcon set sv_maplist "q2dm1 q2dm2"` looks like it works and silently does nothing. The
server's `SVC_RemoteCommand` (`sv_conless.c`) tokenizes the incoming packet, then
rebuilds the command line by concatenating `Cmd_Argv(i)` for i>=2 separated by spaces.
The tokenizer has already consumed the quotes, so `Cmd_ExecuteString` receives
`set sv_maplist q2dm1 q2dm2` — N arguments instead of 2. `set` prints
`usage: set <variable> <value> [u / s]` into the rcon reply and the cvar is never
assigned. Re-quoting, escaping (`\"`), or single quotes do not help: quoting is lost at
tokenization, before any code you can influence. This is not a client bug — nothing sent
over rcon can carry a space inside one cvar value.

How to avoid: never send a multi-word value over rcon. Find a separator the *consumer*
accepts that is not a space. For `sv_maplist`, `EndDMLevel` tokenizes on `" ,\n\r"`
(`g_main.c`), so comma-joined and unquoted works: `set sv_maplist q2dm1,q2dm2,q2dm3`.
Always verify a `set` by reading the cvar back (`rcon sv_maplist` →
`"sv_maplist" is "…"`) rather than trusting an empty/OK-looking reply — this bug hid for
months behind a command that *appeared* to succeed, and it was the actual cause of the
empty-`sv_maplist` `maps/.bsp` server crash.

## Sources
- qctrl: `crates/api/src/main.rs` (`sv_maplist_value`, `push_sv_maplist`)
- yquake2: `src/server/sv_conless.c` (`SVC_RemoteCommand`), `src/game/g_main.c` (`EndDMLevel`)

# Never run a qbots fleet at a Q2 server with no qctrl running

A qbots fleet plus an empty `sv_maplist` kills the server. The bots are the trigger, but
the missing `sv_maplist` is the loaded gun, and **qctrl is the only thing that keeps it
unloaded** — it pushes `sv_maplist` on startup and re-pushes it every 60s (a server
restart wipes the cvar). Run the fleet with qctrl down and you re-arm the crash.

The chain: Q2 never leaves intermission on its own — `ClientThink` requires a *connected
client* to press `BUTTON_ANY` (`client.c:2122`), so an unattended server parks in
intermission forever once the timelimit hits. qbots bots, on joining, see that and
deliberately "press ATTACK to advance the level" — which is the *right* behaviour, and
exactly what the server was waiting for. The changelevel then fires, reads an empty
`sv_maplist`, resolves the next map to `""`, and `Com_Error`s:

    Server crashed: Couldn't load maps/.bsp

Note the failure mode: `q2ded` does **not** exit. `Com_Error(ERR_DROP)` drops it to a
no-map state, so the process is still alive and the container still "up" while the server
answers nothing on UDP. It looks like a network problem; it is a dead server. Revive with
a single rcon `map <name>` — no restart needed.

How to avoid: **start qctrl first, always** — before any fleet, in dev as in prod. Verify
`sv_maplist` is actually populated (read it back; see the rcon-spaces pitfall above — a
`set` that *appears* to succeed may have silently done nothing). If you must run bots at a
bare server, push a maplist by hand first. Corollary for anyone testing the map clock: a
frozen `serverframe` with a climbing `age_ms` on the beacon means the server is parked in
intermission, not that the beacon is broken.

Discovered twice: once in production (2026-07-12, qctrl Plan 12's founding incident) and
again during Plan 13/66 verification (2026-07-13) by doing precisely what Plan 12 forbids.

## Sources
- qctrl: `crates/api/src/main.rs` (`spawn_sv_maplist_sync`, `spawn_sv_maplist_watchdog`), `crates/api/src/rotator.rs` (module doc — why intermission needs an owner)
- qbots: `crates/brain` (intermission → press ATTACK), `context/plans/64_map_change_survival_tracker.md` (forensics)
- yquake2: `src/game/g_main.c` (`EndDMLevel`), `src/game/player/client.c:2122` (`ClientThink` / `exitintermission`), `src/server/sv_init.c` (`SV_SpawnServer` → `Com_Error` on a missing BSP)

# nginx package-cache: regex-location proxy_pass drops the URI rewrite, and temp dirs need one-level paths
When building an nginx reverse cache for OS package repos (slop/cache, `pkgcache`), two
non-obvious things bit during verification.

(1) **Nested regex `location` + `proxy_pass` path remap.** To give immutable `.rpm`/`.deb`
files a long TTL while metadata stays short, you nest a `location ~* \.rpm$ {}` inside a
prefix `location /fedora/ {}`. But a *regex* location's `proxy_pass` MUST NOT carry a URI
part — nginx forwards the (normalized) request URI verbatim. So the parent's tidy
`proxy_pass https://host/pub/fedora/;` remap is LOST in the nested block: `/fedora/x.rpm`
would hit the upstream as `/fedora/x.rpm` (404) instead of `/pub/fedora/x.rpm`. Fix: re-apply
the remap explicitly with `rewrite ^/fedora/(.*)$ /pub/fedora/$1 break;` then
`proxy_pass https://host;` (no URI). Prefix locations *can* use a URI in proxy_pass; regex
ones cannot. Always test the nested branch, not just the prefix.

(2) **`*_temp_path`/cache dirs are created with a single `mkdir()`.** nginx does not create
intermediate parents. On a fresh bind-mounted empty volume, `proxy_temp_path
/var/cache/nginx/tmp/proxy` fails with `mkdir() ... (2: No such file or directory)` because
`tmp/` doesn't exist. Keep every temp/cache path exactly one level under the volume root
(`/var/cache/nginx/proxy_temp`, matching the stock image layout) so the single mkdir works.

Bonus (env, not code): rootless podman here failed to even pull the base image — short-name
resolution off (`no unqualified-search registries`) and a subuid/graphdriver mismatch
(`potentially insufficient UIDs or GIDs`, vfs-vs-overlay). Fully-qualify FROM with
`docker.io/...`; the subuid issue is a host setup fix (`podman system migrate`, check
`/etc/subuid`). Verified the image with docker instead.

## Sources
- slop/cache: `conf.d/pkgcache.conf` (nested `.rpm`/`.deb` regex locations + `rewrite`), `nginx.conf` (`*_temp_path`), `Dockerfile` (`FROM docker.io/...`)

---

# `set -e` plus `[[ cond ]] && assign` silently truncates a script

A statement of the form `[[ cond ]] && var=value` returns non-zero when the condition is
false. Under `set -e` that non-zero status is the exit status of a top-level statement, so
**the shell exits right there** — no error, no message, exit code 0 from the trap or 1
from the shell. The idiom is safe inside an `if` condition or as a non-final element of a
`&&`/`||` chain, which is why it looks fine in review and in most of the places it is
copied from.

Concretely, in a GPU sampler:

```bash
set -euo pipefail
[[ -r "$hwmon/energy1_input" ]] && energy_file="$hwmon/energy1_input"   # file absent
emit "$header"        # never runs; script already exited
```

The observed symptom was a capture script that produced an **empty file and exited 0**.
For measurement tooling this is the worst possible failure: it is indistinguishable from
"the thing being measured was idle", and it silently truncates every run that takes an
optional-probe branch. The bug only fires on machines where the optional file is missing,
so it survives testing on the developer's box.

## Fix / How to avoid

Use an explicit `if` block for conditional assignment, or terminate the statement with
`|| true` when the guard is genuinely optional:

```bash
if [[ -r "$hwmon/energy1_input" ]]; then energy_file="$hwmon/energy1_input"; fi
```

Rule of thumb: under `set -e`, never let `[[ ... ]] &&` be the *last* command of a
statement. Grep for `^\s*\[\[.*\]\] &&` before shipping any script that writes data a
human will later trust.

## Sources
- slop/gpu: `scripts/gpu-survey.sh`, `scripts/record.sh`, `scripts/launch-game-debug.sh`

# bash `set -e` silently kills loops that use `((i++))` as a counter

Under `set -euo pipefail`, a bare arithmetic command `((i++))` used as a statement is a
*command* whose exit status is derived from the arithmetic *result*, not from success. Post-
increment evaluates to the OLD value, so the very first `((ok++))` when `ok=0` evaluates to
0 → exit status 1 → `set -e` terminates the script on the spot. The failure is invisible: no
error message, no non-zero exit at top level if it happens inside a function whose output is
already partially printed. Symptom in the affinity script: the per-user summary line and the
entire second user's section just never printed, while the header line did. It looks like a
logic/data bug (`the second user has no processes`), not a shell bug.

Avoid: never use `((i++))`/`((i--))` as a standalone statement in a `set -e` script. Use
`i=$((i + 1))`, or `((i++)) || true`, or pre-increment `((++i))` (which evaluates to the new
value — still lands on this trap whenever the new value is 0, e.g. counting up from -1).
Note the related-but-safe case: in an `a && b` list where `a` fails, `set -e` does NOT exit,
because only the command following the *final* `&&`/`||` is checked. So `((VERBOSE)) &&
printf ...` and `[[ -z $x ]] && x=foo` are fine as-is; the bare `((...))` is the hazard.
Same trap applies to `let i++` and to `((flag))` used as a standalone truth test.

## Sources
- slop/affinity: `bin/game-affinity` (`apply_to_user` ok/fail counters, `cmd_watch` pass counter)

# X server on a multi-seat box is root-owned, so uid matching never finds it
Pinning "everything belonging to user U" by scanning `/proc/*/status` for `Uid:` silently
misses the single most latency-critical process in an X session: the X server itself. On a
multi-seat box (LightDM/GDM driving two seats) X is spawned by the display manager as
**root** — `/usr/bin/X :1 -layout seat1 -seat seat1 -auth /var/run/lightdm/root/:1`. A uid
filter drops it, so the game tree and the audio stack get pinned to a CCD while the X server
that composites their frames stays free to float across every CPU on the machine. The bug is
invisible because the pin *appears* to succeed: process counts look plausible and every pid
reported is genuinely the right user's. Wayland hides the problem — the compositor (labwc,
sway) and Xwayland do run as the user, so the same code is correct for one seat and wrong
for the other.

Avoid: attribute display-server processes by **seat**, not uid. `loginctl show-user U -p
Sessions --value`, then `loginctl show-session N -p Seat/-p Display --value`, gives the
user's seat (`seat1`) and display (`:1`); match any `X`/`Xorg` process whose cmdline contains
`-seat <seat>`, `-layout <seat>`, or the display as a standalone argument. The same
seat→hardware path answers "which GPU is this user's": `/sys/class/drm/cardN` carries
`ID_SEAT` in udev properties (absent means seat0), and `cardN/device/irq` +
`device/msi_irqs` give the interrupt line to steer onto that user's CCD.

## Sources
- slop/affinity: `bin/game-affinity` (`desktop_for_user`, `seats_of_user`, `irqs_for_user`)

# scaling_cur_freq can be a cached constant, not a measurement
Diagnosing "the CPU is not maxed but frames are slow" on a Ryzen 5950X, every userspace
source of CPU clock agreed on 3368.5 MHz — `/sys/.../cpufreq/scaling_cur_freq`, `lscpu -e=MHZ`,
and the monitors that read them. The number was identical with the core idle and with the
core pinned at 100% by a busy loop, which is the tell: a real aperf/mperf-derived reading
moves. Under `amd_pstate` (and other drivers that do not implement `cpuinfo_cur_freq`),
`scaling_cur_freq` can report the policy's cached target rather than the achieved clock, so
it neither proves boost is working nor proves it is not. Two separate attempts to confirm a
boost cap from sysfs were inconclusive because of this.

The mirror-image trap on the same box: `/proc/cpuinfo` "cpu MHz" *is* aperf/mperf-derived,
but an **idle** core has no recent delta and falls back to reporting exactly the policy
maximum. So idle cores read 5086.181 MHz (precisely `cpuinfo_max_freq`) and busy cores read
the true 3368 MHz — which looks exactly like working boost that "drops under load", and is
the reverse of the truth. Two readings that disagree in opposite directions, both wrong.

Avoid: measure clock from the cycle counter, which cannot be cached.
`perf stat -e cycles -- taskset -c 3 bash -c 'end=$((SECONDS+3)); while [ $SECONDS -lt $end ]; do :; done'`
then divide the cycle count by the elapsed seconds perf prints — that gave 9.695e9 / 2.8817 s
= 3.364 GHz against a rated 5086 MHz boost, proving the cap. `cycles:u` counts without root
at the common `perf_event_paranoid=2`. `turbostat` is the other correct tool. Corollary: a
value that is suspiciously round, or identical across all cores, or unchanged between idle
and load, should be treated as a constant until a second independent method agrees.

## Sources
- slop/affinity: `perf_notes.md` (Finding 1, Finding 2)

# EINVAL from a cpufreq sysfs write does not mean the value was invalid
Writing `1` to `/sys/devices/system/cpu/cpufreq/boost` as root returned `Invalid argument`,
which reads like a rejected value and sent the investigation looking for a syntax or
permissions problem. It is neither. `store_boost()` in `drivers/cpufreq/cpufreq.c` validates
the value, then calls `cpufreq_boost_trigger_state()` and collapses **any** driver-side
failure into `-EINVAL` -- so a driver returning `-ENOTSUPP` surfaces to userspace as
"Invalid argument". On this box `amd_pstate` refused because `X86_FEATURE_CPB` (the `cpb`
flag in `/proc/cpuinfo`) was absent: firmware had masked Core Performance Boost, so no
sysfs, module-parameter or governor change could ever have worked.

Avoid: when a cpufreq (or similar) sysfs write returns EINVAL, read `dmesg` immediately --
the kernel logs the real reason next to the failure, here
`cpufreq: store_boost: Cannot enable BOOST!`. Then check whether the CPU even advertises the
capability (`grep -x cpb` over `/proc/cpuinfo` flags for AMD boost) before hunting for a
userspace culprit. Generally: a sysfs errno is whatever the last layer chose to return, not
a description of your input; treat `dmesg` as the actual error message. Boost gated this way
is fixable only in BIOS (Core Performance Boost = Auto), or at runtime by clearing
`MSR_K7_HWCR` (0xC0010015) bit 25 CPBDIS.

## Sources
- slop/affinity: `perf_notes.md` (Finding 1)

# Restarting one lightdm seat can destroy that seat permanently
LightDM drives every seat from one daemon, so `systemctl restart lightdm` restarts all of
them. Cycling a single seat means terminating its session or its X server and letting lightdm
rebuild it — but every such path funnels into `seat_switch_to_greeter`, which calls
`seat_stop` when it cannot bring a greeter up (seat.c:508-509, 855-856). `find_greeter_session`
skips stopping sessions (seat.c:532), so lightdm always builds a *new* display server; there is
no falling back to the greeter that was already on screen. If that new X fails to start, the
Seat object is destroyed. For any seat other than seat0 nothing recreates it at runtime:
`AddSeat` returns "AddSeat is deprecated" (display-manager-service.c:229) and the logind re-add
path only exists when `logind-check-graphical=true` (lightdm.c:511-512). Recovery is a full
daemon restart, which drops the very seat you were protecting. `loginctl terminate-seat` is the
worst offender — it kills the greeter session directly (seat.c:841-848). Note also that seat0
alone gets `exit-on-failure=true` hardcoded *after* config load (lightdm.c:418-419), so it
cannot be disabled from lightdm.conf, and a seat0 stop exits the whole daemon.

Avoid: before ever cycling a seat, put `type=local;local` in its lightdm.conf section — on seat
removal lightdm skips the first type and rebuilds from the next (lightdm.c:224-256), buying one
automatic recovery. It is read at `add_login1_seat` time, so it only arms after the next daemon
start. Prefer terminating a live user session over restarting a seat already at the greeter,
which risks everything for nothing. Never address a seat via `dm-tool` or a D-Bus path:
`/org/freedesktop/DisplayManager/SeatN` is a bare registration counter
(display-manager-service.c:481) that is unrelated to logind names and increments on every seat
restart — on cosmo, DBus `Seat0` was logind `seat1`. Use `loginctl` seat names only. Reading
the control flow shows which paths dodge a guard; it does not show whether the replacement
display server will actually start.

## Sources
- slop/scripts: `lightdm-restart-seat`
- slop/context: `lightdm.md`

# Upstream sources do not tell you what the installed binary does
Diagnosing lightdm on a Gentoo box, `desired-display-number` in `/etc/lightdm/lightdm.conf`
was checked against the upstream 1.32.0 tarball and against the distro's patch tarball, found
in neither, and written off as an inert leftover key — in a commit, in a context file, and in
a recommendation to delete it from the config. It was in fact a locally written feature that
pins a seat's X display number, very much live in the running daemon. It was invisible to that
search because `eapply_user` patches live in `/etc/portage/patches/<cat>/<pkg>/` and never
appear in the ebuild, in `SRC_URI`, in the distfiles, or in the `PATCHES` array recorded in
`/var/db/pkg/.../environment.bz2`. Searching every overlay for the string also finds nothing.
The same blind spot applies to any distro's user-patch mechanism, to `-r` revision bumps whose
ebuild has since been re-synced away, and to hand-built installs.

Avoid: when a config key, symbol, or flag looks unrecognised, ask the installed artifact rather
than the source you happen to have. `strings -a /usr/sbin/foo | grep <key>` settles it in one
command; `nm -D`, `--help`, and the package manager's own file list are the same move. Check
`/etc/portage/patches/` (Gentoo), `debian/patches/` and `dpkg -l` versions, or the RPM spec
before concluding a feature is absent. "Not in upstream" and "not in this binary" are different
claims, and only the second one licenses telling someone their config line does nothing.

## Sources
- slop/context: `lightdm.md` (desired-display-number)

# A state enum named after a protocol state that does not mean the same thing

qbots' `ConnState::Active` reads like Quake 2's `ca_active` ("spawned, receiving frames").
It is not: the crate enters `Active` on `svc_serverdata`, which is the START of the reliable
configstring/baseline pull, while the server still holds the client in `cs_connected` and
drives it forward with reliable `cmd configstrings N K` / `cmd baselines` / `precache`
stufftexts that each need a prompt reply. A netchan change gated on `state != Active`, meant
to match the reference client's "no cmd-less packets once active", silenced every one of
those replies for up to a tick. A single bot tolerated it (a 50 s live run looked fine); a
24-bot join did not — the server dropped 10 of 24 mid-handshake with a bare `svc_disconnect`
(the `SV_DropClient` shape for an unspawned client: no `ClientDisconnect` print). The commit
had a green suite, a vendor-cited rationale, and a correct A/B against the netchan source; it
was wrong about what the enum variant meant in *this* codebase.

Avoid: before gating behaviour on a state name, read where the variant is assigned, not what
it is called — one `grep "State::Active ="` would have shown `svc_serverdata`. When a
protocol has a well-known state machine, either mirror its names exactly or name the local
states after the local event (`ServerDataSeen`, `Spawned`). The fix was a predicate on the
actual observable (`state == Active && frame.is_some()`, the reference's first-parsed-frame
line) rather than the name. And: verify netchan/handshake changes with a many-client join,
not one client — starvation of a request/reply pull only shows under contention.

## Sources
- qbots: crates/client/src/conn.rs (`Conn::spawned`, `on_recv`; commits 8e4546290 → 8d8645f24)
- qbots: context/pitfalls.md ("`clc_move` sent the same usercmd 3×", corollary)

# CMake enable_language(CUDA) self-seeds CMAKE_CUDA_ARCHITECTURES before your default runs

`enable_language(CUDA)` initializes `CMAKE_CUDA_ARCHITECTURES` itself (historically to `75`)
the first time it runs, and a project default written as `if(NOT DEFINED ...)` AFTER the
`enable_language()` call sees an already-defined variable and never fires. The cache value then
seeds every `nvcc` invocation, kernels compile for `sm_75`, and a Blackwell (sm_120) / newer
driver rejects the artifact with "PTX compiled with an unsupported toolchain" — a toolchain-sounding
error that is really an architecture mismatch. Any `--arch=` passthrough or preset-style override
is silently dead for the same reason if the override check sits after the language call.

Avoidance: set `CMAKE_CUDA_ARCHITECTURES` (and any honor-the-user-cache `if(NOT CACHE ...)`
logic) BEFORE `enable_language(CUDA)`; treat user cache entries as authoritative over project
defaults. Diagnostic: CMake configure banner prints the arch line — verify it there, not in
build logs after a failure.
## Sources
- kin (vendor/azu): CMakeLists.txt — arch default must precede enable_language; fixed 89;120 for RTX 4060 + Blackwell PRO 6000

# Lazy `if(!ptr)` GPU scratch buffers survive a resize and go stale

Point-cloud/raycast scratch buffers allocated lazily on first use (`if (!d_pc_is_valid_) cudaMalloc(n)`)
are correct until the owning object changes size. If a TSDF volume grows (setParams / resolution
bump) the buffers keep the OLD element count while consumers assume the new one — silent
out-of-bounds reads or garbage frames, not a clean error. The lazy pattern has no place to put
the invalidation, because "first use" already happened.

Avoidance: any setter that changes capacity must call a guarded, idempotent `freeGPU()`-style
teardown BEFORE the next lazy reallocation; free every scratch pointer, not just the first
(`d_pc_is_valid_/offsets_/out_points_/out_colors_` in Azu), since partial frees leave the same
class of stale buffer. Mirror the teardown in the HIP twin. Test by growing the volume mid-session,
not just boot-size.
## Sources
- kin (vendor/azu): src/tsdf/TSDFVolume.cpp setParams, TSDFVolume_cuda.cu/_hip.hip freeGPU

# Kinect v1 free-hand room scan: default TSDF box smaller than the room ⇒ "Tracking lost" loop

A KinFusion-style tracker fails as a *loop*, not a crash: camera walks outside the fixed TSDF
volume (default 256³ @ 10 mm = 2.56 m box), live points stop finding model correspondences, and
the UI repeats "Tracking lost!" while frames keep integrating whenever the user swings back.
Signature in logs: valid_live huge, valid_model collapsed (observed 304190 vs 11744) — the camera
sees the room but not the *model*. Nothing is broken; the capture volume is a shoebox.

Avoidance: match volume to the room before scanning (Room preset, or resolution 256 with voxel
12-15 mm), raise ICP distance threshold toward 0.15, and scan in arcs/traverses — rotation about
the camera position moves the FOV out of a small box even without translation. GUI aids that make
this self-evident: overlap % gauge (valid_model/valid_live, note it tops out ~85-92 % at identity
pose) and a wireframe cage of the volume, amber when the pose leaves it (inset the exit test:
identity start pose sits exactly on a default origin face).
## Sources
- kin (vendor/azu): TSDFVolume.h defaults, ICPTracker CUDA/CPU counters, PipelineController lost-logging

# libfreenect timestamps are 60 MHz ticks, not µs ⇒ RGB/depth pairing gate silently starves pipeline

`freenect_*_cb(dev, data, uint32_t timestamp)` timestamps are raw Kinect v1 hardware counter
ticks at **60 MHz** (OpenNI2-FreenectDriver VideoStream.hpp divides by 60000 for ms; measured
~2,002,155 ticks per 33.37 ms depth frame). uint32 wraps every **71.58 s**. Azu divided by 1000
("µs → ms"), so a 50 ms pairing window was really **0.83 ms**. Depth (29.968 fps) and RGB
(29.996 fps) run on slightly different periods, so their phase slides ~1,868 ticks/frame: pairs
succeed in ~54-frame (1.8 s) bursts, then nothing for ~34 s. Symptom: "captures a few frames then
hangs" while UI still reports Running and capture fps shows its last stale value. Real 80 s trace:
162/2400 paired; under libfakenect: 0 in 12 s. Base code had the same wrong divisor — harmless
until a strict gate was added on top.

Avoidance: define one tick-unit constant (`kFreenectTicksPerMs = 60000`), compute deltas as wrap-safe
`int32_t(a - b)`, pair each depth frame with the *nearest* RGB within ~half a frame (17 ms), and
publish depth-only instead of stalling when none fits. Test with a recorded real timestamp trace
and a tick-sweep (phase offsets across a full slip cycle), plus a fakenect end-to-end smoke test
asserting paired fps > N. Show capture fps decaying to 0 when frames stop.
## Sources
- kin (vendor/azu): src/sensor/KinectSensor.cpp onDepth/onRgb, KinectSensor.h pairing gate (commit c311c69)

# Kinect v1 depth intrinsics: 525 px is the RGB camera; IR depth is ~576 px

Unregistered `FREENECT_DEPTH_11BIT` depth is in IR-camera geometry. The common
fx = fy = 525 value belongs to the RGB camera. The unit's own IR focal length comes
from its factory registration: `freenect_copy_registration(dev).zero_plane_info`,
f = reference_distance / (2 * reference_pixel_size) = 120 / (2 * 0.1042) = 575.8 px
(fakenect-record saves the same block as device.json). The 9.7% error cancels under
translation but not rotation: tracking sees ~9% less turn than happened, and a full
spin stops matching itself when it comes back around (synthetic spin: 327 deg tracked,
lost, 34 deg end error; with 575.8: 359.9 deg, 0.3 deg).

Avoidance: read intrinsics from the device registration at init, carry one intrinsics
value through back-projection, ICP projection, integration and raycast, and keep the
525 fallback only for data without calibration. libfakenect serves
freenect_copy_registration from device.json, so replays get it too.
## Sources
- kin (vendor/azu): include/sensor/CameraIntrinsics.h, KinectSensor.cpp init

# Grading ICP frames by inliers / ALL live points starves the model when turning

A tracking gate like "Good if inliers / valid_live >= 0.3" looks harmless, but when
valid_live counts every live point in front of the model camera, points that land
outside the old model image, outside the volume, or on unobserved space all count
against the frame. Turning toward new geometry lowers the ratio, the frame is graded
Poor and not integrated, the model never grows, the ratio keeps falling: Lost after
~15 degrees of slow rotation. KinectFusion integrates every tracked frame for exactly
this reason.

Avoidance: measure fit over correspondences (inliers / points that hit a valid model
pixel) plus RMS and an absolute inlier floor; never let "unseen geometry in view" veto
integration.
## Sources
- kin (vendor/azu): include/tracking/TrackingPolicy.h (policy v2)

# Point-to-plane ICP facing one wall: constant-velocity prediction carries null-space noise

Facing a single plane, sliding along it and rolling about its normal are unobservable:
the solve returns the initial guess plus noise there, Tikhonov damping keeps it near the
guess, and a constant-velocity motion model turns that noise into velocity and
re-applies it every frame. A synthetic in-place 360 degree spin drifted 0.35 m while
graded Good the whole time.

Avoidance: keep the final undamped J^T W J, eigen-decompose it, and hold motion along
eigen-directions below ~5e-3 of the largest eigenvalue at the previous pose
(degeneracy-aware update; 2e-2 started discarding real yaw). Drift fell to ~3 mm.
## Sources
- kin (vendor/azu): TrackingPolicy.h keepObservableMotion, ICPResult::information

# Kinect v1 depth is rolling shutter: fast handheld sweeps bend every frame

The Kinect v1 IR sensor reads its rows top to bottom over most of the ~33 ms frame, so
each depth row is seen from a slightly different pose. A 90 deg/s pitch sweep stretches
or squashes the frame vertically by ~1.5 deg top to bottom; a pan shears it. Rigid ICP
cannot absorb that: on a handheld photosphere-style room take the point-to-plane RMS
rose from ~4 mm (still) to 10-20 mm, correlated with pitch rate (r = 0.58), not depth.
Above the RMS gate the frames grade Poor, integration stops, the model stops growing,
and the next flat wall ends in Lost. Looks like "noise at range", is not.

Avoidance: unwarp each row by the constant-velocity step before ICP (pose at row time =
mid-row pose * exp(s * log(step)), s = (v/(H-1) - 0.5) * readout / period), resampling
by inverse mapping so there are no splat holes. Readout ~20-33 ms fits (mean RMS in the
worst segment 15.1 -> 8.7 mm); a negative readout makes it worse, which confirms the
direction. Also tell the operator to sweep slower (<= ~30 deg/s).
## Sources
- kin (vendor/azu): include/sensor/RollingShutter.h (AZU_RS_READOUT_MS), cap_001

# Nondeterministic GPU ICP reductions make single-run A/B comparisons meaningless near a failure

Float atomics in a GPU reduction sum in a different order every run. Far from a failure
the results agree to ~1e-6; near the edge (the frame where tracking is lost) the tiny
differences pick different basins, and after the first loss relocalization amplifies
them. Four identical replays of one recording gave 397-908 Good frames and 89-359 deg
of tracked yaw. An A/B "win" from one run each is noise.

Avoidance: compare only up to the first loss (it was stable: same frame every run), or
run each variant several times and compare distributions; make the reduction
deterministic (fixed-order block sums) before trusting end-to-end metrics.
## Sources
- kin (vendor/azu): tools/azu_replay.cpp runs on cap_001; ICPTracker_cuda.cu reduction

# Constant-velocity prediction replays a relocalization jump

A predictor of the form `predicted = current * (last^-1 * current)` treats whatever
happened between the last two frames as motion. After a relocalization, `current` is
the re-acquired pose and `last` is the stale pose from before the loss, so the next
frame is predicted one whole jump further (cap_001: 16.6 deg / 116 mm). ICP from that
guess fails or lands wrong, the retry from the previous pose may also miss, and three
failures later the track is lost again, right after a correct recovery. A separate
velocity model in the same code already reset on relocalization; the default path did
not.

Avoidance: on any pose that is not motion (re-acquisition, reset, manual re-anchor),
set the motion source to the new pose so the next prediction is zero motion. Test it
through the prediction seam, not end to end: end-to-end runs on real data were too
noisy to show it.
## Sources
- kin (vendor/azu): src/app/PipelineController.cpp (last_pose_ on re-acquisition), tests/pipeline_gravity_contract.cpp (D)

# A re-acquired pose can have the orientation right and the position wrong

Relocalization that scores hypotheses by ICP fit can lock onto a basin with the
right rotation (and a clean fit: 7.7 mm RMS, tilt 5 deg vs gravity) but a position
~26 cm off. Integrated at once, it writes a ghost into the model; the next frame's ICP
then wants to move 26 cm, trips the per-frame motion gate, and the track is lost
again. Gravity cannot see position or yaw.

Avoidance: probation. Integrate nothing until N (3) consecutive Good frames have
tracked from the re-acquired pose; any failure goes straight back to relocalizing from
the pre-re-acquisition pose. A self-consistent wrong basin can still pass (synthetic:
21.6 cm off at 15 deg from the last good pose), so the relocalizer's reach matters too.
## Sources
- kin (vendor/azu): PipelineController.cpp (reacquire_probation_), big-fix-two T4.5

# Labelling relocalization results against pre-loss frames only mislabels correct ones

To judge whether a re-acquisition was right, I compared each re-acquired frame's RGB
with the most similar-posed frame tracked before the FIRST loss. After a correct
re-acquisition, tracking maps new areas (a closet, shelves); a later re-acquisition of
those areas then has no pre-loss twin, looks "wrong", and I declared 7 of 8 wrong on a
run that was mostly right. Worse, the verdict drove a threshold change.

Avoidance: label against the most similar pose among ALL frames tracked Good before that
re-acquisition's loss, and state the pose distance next to the pair. Remember chains: a
frame tracked after a wrong re-acquisition "confirms" the wrong basin. Check the final
mesh too (duplicated/rotated structure is the tell), not only per-event labels.
## Sources
- kin (vendor/azu): cap_001 relocalization analysis; tracking/Relocalizer.h max_visited_*

# Depth-only relocalization in a plain room: fit and consistency do not tell right from wrong

On a handheld photosphere take (cap_001), wrong re-acquisitions (closet doors matched to
the wall under a monitor, bare ceiling corners to other corners) passed ICP at Good fit
and render-and-compare at 0.6-0.96 consistency, as high as right ones. The information
matrix constraint ratio, colour NCC against the model, and rotation/translation from the
last good pose all overlapped too. Accepting them wrote rooms in twice (a second window
and desk rotated 90 deg).

Avoidance: require the re-acquired pose to be near one the camera actually tracked
(within 0.2 m and 45 deg of a stored Good pose): right ones sat 4-15 cm from such a pose,
wrong ones 26-142 cm. Prefer waiting over guessing; verify with the mesh.
## Sources
- kin (vendor/azu): tracking/Relocalizer.h (max_visited_distance_m / max_visited_angle_deg)

# OpenMP `schedule(dynamic)` + per-thread float sums: the CPU path is nondeterministic too

The CPU ICP summed its 6x6 normal equations into per-thread accumulators under
`schedule(dynamic, 32)`, then combined them in thread order. Dynamic scheduling hands rows
out first-come, so which rows land in which partial sum changes run to run, and float
addition is not associative. On a marginal frame the difference flipped a Good/Poor
grade: a synthetic room-spin test passed alone and in most gate runs, and failed in
others (lost at 121-123 deg, 77/249 Good). It looked like a regression from unrelated
changes and cost several gate cycles to tell apart from one.

Avoidance: for float reductions use `schedule(static)` (same rows per thread every run)
and combine partials in a fixed order; the result is then bit-reproducible for a given
thread count (results still differ ACROSS thread counts, so pin `OMP_NUM_THREADS` in
tests). Before blaming a change for a flaky failure, run the test 3x at the same thread
count and diff the numbers: identical = deterministic, investigate; different = fix the
nondeterminism first. After the fix: 3/3 identical runs, 249/249 Good.
## Sources
- kin (vendor/azu): src/tracking/ICPTracker.cpp (track level accumulation), tests pipeline_spin_room_preset

# Parallel OpenMP test processes spin-starve each other (set OMP_WAIT_POLICY=PASSIVE)

A test gate ran 4 ctest jobs at once, each with OMP_NUM_THREADS=16, pinned to the same
16 CPUs. libgomp spin-waits at barriers and only throttles the spin when ONE process has
more threads than CPUs, so four processes with 16 spinning threads each burned the CPUs
the working threads needed. A relocalization test with thousands of short parallel
regions took 13 s alone and 195-197 s in the gate, and timed out (240 s) in Debug while
passing its checks. It looked like the new feature had made the test slow.

Avoidance: when several OpenMP processes share a CPU set (ctest -j, parallel benches),
export OMP_WAIT_POLICY=PASSIVE: 4 concurrent copies went 210 s -> 36 s, and the whole
Release lane 202 s -> 176 s. It is not free: lockstep pipeline tests with many tiny
regions got 10-40% slower (thread wake-up), and a single live process gained nothing,
so set it where processes share CPUs, not blindly in the app. Before blaming code for a
slow test, time it alone vs under the gate's concurrency.
## Sources
- kin (vendor/azu): scripts/gate.sh, tests relocalizer_contract / pipeline_*_contract

# `git log --since=<YYYY-MM-DD>` silently skips that day's commits

A premise check meant to ask "did anything change since this plan was written?" ran
`git log --since=2026-10-03 -- <files>` on the day the plan was written. It returned
nothing, even for commits made minutes earlier, so the check always answered "unchanged"
on day one. Git reads a bare date as that date *at the current time of day*, so with a
12:56 clock `--since=2026-10-03` means "after 12:56 today". Verified: 0 commits with the
bare date, 7 with `--since="2026-10-03 00:00"`. Even with midnight added, a date cannot
tell commits from before the plan apart from commits after it on the same day.

Avoidance: compare against a commit, not a date. For "what changed since file X was
added", take the commit that added it as the base:
`base=$(git log --diff-filter=A --format=%h -1 -- X); git log "$base"..HEAD -- <files>`.
If a date is unavoidable, always spell out the time (`"<date> 00:00"`) and treat
same-day results as ambiguous.
## Sources
- skills/hands-plan: verbs/resume.md (premise refresh), found by the end-to-end test run

# `git log --grep='[P1]'` is a regex character class, not the literal tag

A close-out audit looked for a plan's commits with `git log --grep='[P1]'` to check that
every task was committed under the `[P1][T…]` tag format. Unquoted brackets in a regex are
a character class: the pattern matches any subject containing `P` or `1`. It reported a
commit `[plans] scaffold … (hands-plan v1)` as belonging to Plan 1, through the `1` in
`v1`, so the audit could count commits that are not the plan's. Verified: 6 matches with
the regex, 5 with `-F`.

Avoidance: grep commit tags as fixed strings, `git log -F --grep='[P1]'`, or escape the
brackets (`'\[P1\]'`). In a monorepo, also scope by path (`-- <sub-project>`), because
plan numbers repeat across sub-projects with their own plan systems.
## Sources
- skills/hands-plan: verbs/close.md, verbs/status.md (commit audits), found by the end-to-end test run

# Claude Code never loads a sub-project's `AGENTS.md` — only `CLAUDE.md`

[OBSERVED 2026-10-04] qctrl kept every agent rule — the pre-commit gate, TDD, the commit format,
"never commit broken code" — in a root `AGENTS.md`, with no `CLAUDE.md` beside it. Claude Code
auto-loads `CLAUDE.md` files (the user's global one, plus the working directory and its
ancestors), not `AGENTS.md`. A full session with the working directory at `qctrl/` loaded only
`~/.claude/CLAUDE.md` and `slop/CLAUDE.md`. qctrl's own rules were never in context, so they
were never followed, or knowingly broken. Nothing warns about this: the file exists and humans
reading the repo assume agents read it too. It surfaced only because a plan-system resync asked
which root files exist.

How to avoid: every sub-project whose rules live in `AGENTS.md` gets a `CLAUDE.md -> AGENTS.md`
symlink (or the reverse pair), committed with the file. Mirror the pair direction the project
already uses; `slop/` and `qbots/` already have pairs. Find the gaps from the slop root:
`for d in */; do [ -e "$d/AGENTS.md" ] && [ ! -e "$d/CLAUDE.md" ] && echo "$d"; done`.
After adding it, a fresh session started in that directory should list the file among its loaded
instructions.

## Sources
- qctrl: `AGENTS.md`, `CLAUDE.md` (symlink added in Plan 14 T6)

# hp-scan LEFTOVER fires on a plan that *mentions* template slots or stamps

[OBSERVED 2026-10-04] hands-plan's `hp-scan` reports `LEFTOVER` for any active plan or tracker
line that looks like an unfilled skeleton: a template slot (a CAPS name in double braces), the
title slot, a `# Plan NN` heading, a date-pattern `Created:`/`Start date:`, or the hands-plan
version stamp (`bin/hp-scan`, `LEFT_RE`). It cannot tell an unfilled skeleton from prose *about*
those things, and a plan-system migration plan is exactly that prose. qctrl Plan 14 named slots
and the stamp literally in its task text, and its first self-check printed a screen of
LEFTOVER records. After the rewording, one tracker note written in T7 (quoting the literal stamp)
brought a record back, and `status` reported it until close. That's two rounds for one pattern.

How to avoid: in plans and trackers, write slot names bare (`R_GATE`, `CODE_LANG`) and describe
stamps ("the hands-plan v1 line-1 stamp") instead of quoting them. The literal forms belong only
in the skill's templates, and in `hp-scan`'s own regex. Re-run `hp-scan --brief .` after
writing *any* plan or tracker text, not just at creation. Completed plans aren't scanned, so a
leftover found at close can simply be reworded in the close commit.

## Sources
- skills/hands-plan: `bin/hp-scan` (`LEFT_RE`)
- qctrl: `context/plans/completed/14_hands_plan_v1_migration*.md`

# Immich REST `completed` job count is always 0 — can't derive throughput from it

[OBSERVED 2026-10-05] `GET /api/queues` (and legacy `/api/jobs`) return BullMQ counts
`{active, completed, failed, delayed, waiting, paused}`. It looks like `completed` should be a
monotonic counter you can diff for jobs/sec. It isn't: Immich's `config.repository.ts` sets BullMQ
`defaultJobOptions.removeOnComplete: true`, so finished jobs are deleted and `completed` stays at
0. `failed` *is* kept (`removeOnFail: false`) and is monotonic until someone clears failed jobs.
Diffing waiting+active+delayed ("drain") works only while nothing new is enqueued. Uploads,
library scans and chained jobs (e.g. thumbnails → smart search) hide completions.

How to avoid: for real throughput, scrape Immich's Prometheus endpoint. Set
`IMMICH_TELEMETRY_INCLUDE=job` (or `all`) and scrape the **microservices** worker on `:8082/metrics`.
That's where jobs run; `:8081` is the API worker and has no job counters. Read
`immich_jobs_<job>_{success,skipped,failed}_total`. Counters are per *job name*, not per queue,
appear only after the first job of that kind runs, and reset when the worker restarts, so rebase
on decreases. Use REST only for queue depth / pause state, and label any drain-based rate as a
lower bound.

## Sources
- immich: `src/source.rs` (`Drain`, `Poller::poll_metrics`), `src/stats.rs` (`Stats::push` reset rebase)

# Podman's default `podman` network has DNS disabled — compose service names don't resolve

[OBSERVED 2026-10-06] Recreating the Immich stack under podman-compose 1.3.0 crashed the server on
boot with `Error: getaddrinfo ENOTFOUND immich-database`. Postgres was up and listening, so it
looked like a startup race. It wasn't. `podman inspect <ctr> --format '{{range $k,$v :=
.NetworkSettings.Networks}}{{$k}} {{$v.Aliases}}{{end}}'` showed every container on the built-in
`podman` network with the right aliases. `podman network inspect podman --format '{{.DNSEnabled}}'`
→ `false`. Aliases are useless without aardvark-dns, and the default network never runs it. The
`no container with name or ID ... found` lines podman-compose prints first are noise from its
pre-`up` teardown, not the error.

How to avoid: put services that talk to each other by name on a *user-defined* network: top-level
`networks: { app: {} }` plus `networks: [app]` per service. podman-compose creates it as
`<project>_app` with `dns_enabled=true`. Look for whatever pins services to `podman`
(`network_mode: bridge`, or an external `default` network) and remove it. Debug order: the
container's networks → that network's `DNSEnabled` → aliases. Don't touch DB settings or retry
timing first.

## Sources
- immich (deployment on noir, not code): compose `immich` / `immich-database` services

# ONNX Runtime CUDA arena never shrinks — dynamic-shape models ratchet VRAM until OOM

[OBSERVED 2026-10-06] Immich ML container (`release-cuda`, ORT 1.26) sat at ~55 GB with fixed job
concurrency, then died ~1 h after OCR (PP-OCRv5_server) jobs started: `BFCArena::AllocateRawInternal
… Failed to allocate memory`, then thousands of `CUBLAS failure 3 … cublasCreate` (new per-thread
contexts can't get VRAM). Looks like a leak. It isn't: the CUDA EP BFC arena keeps every region it ever
grabbed while the session lives, and OCR det/rec see a new input shape nearly every image. Immich only
sets `arena_extend_strategy=kSameAsRequested` (exact-size regions → fragmentation), and the default
cuDNN `EXHAUSTIVE` search + `cudnn_conv_use_max_workspace=1` add per-shape workspaces. Model TTL never
fires under constant jobs, so nothing is released. Bench: 150 random shapes, single thread, 6.7→15.5 GB.

How to avoid: per Run, pass `RunOptions.add_run_config_entry("memory.enable_memory_arena_shrinkage",
"gpu:<id>")` (frees fully-idle regions; ~13% slower per OCR run). Also set `cudnn_conv_algo_search=
HEURISTIC` and `cudnn_conv_use_max_workspace=0` (no measurable cost). Optionally cap each session with
`gpu_mem_limit` so one runaway model fails its own requests instead of starving all of them. Same bench
patched: flat 792 MB. Diagnose by sampling `nvidia-smi --query-compute-apps` per job type. A
never-falling sawtooth means arena growth, and a straight line means a real leak.
## Sources
- immich: `ml-patch/ort.py` (`OrtSession.run`, `_provider_options_default`), `docker-compose.yaml`

# BullMQ pause moves waiting → paused: backlog-derived rates spike
Immich's `/api/queues` reports BullMQ counts (`waiting`, `active`, `delayed`, `paused`, `failed`).
Pausing a queue moves every waiting job into `paused` at once. Any throughput that is inferred
from the backlog shrinking, e.g. "done += drop in waiting+active+delayed", sees the whole
backlog vanish in one poll and books tens of thousands of fake completions. That poisons the
rate, the totals and the min/max. Resume moves the jobs back, but a rise is ignored as
"enqueued", so the error never cancels out.

To avoid it, count drops in *all* outstanding work (`waiting+active+delayed+paused`), so
pause/resume nets to zero, while in-flight `active` jobs that finish during a pause still count.
Also re-base, counting nothing, on any poll where `isPaused` flips, in case some API version hides
paused jobs from every count. More generally, a state move is not a completion: before treating
a counter drop as work, check every bucket the job could have moved into.
## Sources
- immich: `src/source.rs` (`Drain::update`, `Backlog::outstanding`)

# btrfs + HW RAID: "slow cold reads" was extent scatter, not readahead
noir40 `/main` (btrfs on one PERC H710P RAID-6 VD, 64MB bdi readahead) reads contiguous files cold at
800-880 MB/s, but one model dir read at 164-226 MB/s. The cause was not tuning drift. Each 5GB shard
was ~11k extents averaging 0.4MiB, and nearly every jump between logically adjacent extents was more
than 64MiB (median 20-55GiB, spanning the whole 14TB). That makes every 0.4MiB a full random seek.
Fragment count alone doesn't predict this. Files with 0.12MiB compressed extents still read at 650 MB/s
because their median jump was 0 (the extents are physically adjacent). Likely mechanism (inferred, not
proven): with `compress=zstd`, writeback goes through the async compression path. That path splits data
into ~512KiB chunks and allocates an extent for each one independently. Incompressible chunks then go
out uncompressed, but still one small allocation per chunk. At 73% full, with about 330GB of holes inside
the allocated data chunks, each piece lands in some hole anywhere on the disk. Evidence: a plain `btrfs fi
defrag -t 1G` gave 75-600MiB extents (the inode already had NOCOMPRESS, lsattr `m`) and 730-1000 MB/s.
Re-running it with `-czstd` forced the compression path back on, gave 0.5-0.8MiB scattered pieces again,
and dropped reads to 324-595 MB/s. A dd copy into `chattr +m` files gave 1-18 extents per 5GB shard, with all 21 shards (97GB) read cold at 937 MB/s average.

To avoid it: measure before tuning. FIEMAP (`filefrag -v`, or the 40-line python ioctl at fiemap.py) gives
extents, and the key metric is *physical jump distance* between consecutive extents, not the extent
count. Confirm with dd plus the /proc/diskstats sector delta, which separates real disk reads from cache
hits. As an unprivileged user, `fincore` is a lie: cachestat gives EPERM, and mincore reports every page
as resident for files you can't write. Fix by rewriting the files sequentially WITHOUT compression: plain defrag with
no `-c`, or a single-stream copy into a file pre-flagged `chattr +m`, then mv. Either one unshares any
reflinks or snapshots. NEVER use `defrag -c` on incompressible data. Prevent it with `chattr +m` on model
directories (new files inherit it), or by downloading elsewhere and then copying sequentially.
## Sources
- noir40 host: /main (Qwen3.8-Flash-Next-FP4-Local shards), `main-readahead.sh`

# fail2ban `.local` files: inline `#` comments become part of the value
In jail.local, `ignoreip = 127.0.0.1/8 ::1 192.168.0.0/16   # your LAN + home IP` did not strip the
comment. `fail2ban-client get sshd ignoreip` listed `#`, `your`, `LAN`, `home`, ... as ignore entries.
`findtime = 1d   # ...` and `bantime = 1d   # ...` lines had the same junk appended. `reload` still said
`OK`, so nothing flagged it. A second trap in the same file: a per-jail `ignoreip` REPLACES the
`[DEFAULT]` one instead of adding to it. The house IP was in `[DEFAULT]` but missing from `[sshd]`, so a
honeypot jail that inherited DEFAULT would ignore the house while sshd would not. Related:
`findtime = 1` (no unit) means 1 SECOND. fail2ban drops log lines older than `now - findtime`, so a tiny
window can silently discard real failures. `fail2ban-regex` does not apply findtime and will still show
matches.

To avoid it: put comments only on their own line in fail2ban configs. After every reload, read the values
back: `fail2ban-client get <jail> ignoreip|findtime|bantime`. Find stray trailing comments with
`grep -nE '^\s*[a-z_]+\s*=.*#' jail.local jail.d/*.local`. Keep `ignoreip` in `[DEFAULT]` only. Always
give findtime and bantime units (`1d`, `1w`).
## Sources
- ahands.org host: /etc/fail2ban/jail.local ([sshd], [DEFAULT])

# systemd `PrivateUsers=true` cancels `AmbientCapabilities=CAP_NET_BIND_SERVICE`
endlessh (upstream unit: DynamicUser, PrivateUsers=true, RestartSec=30) failed to bind port 22 with
`endlessh: fatal: Permission denied` and restarted every 30s. Adding the capability alone is not enough.
Binding a port below 1024 checks CAP_NET_BIND_SERVICE in the user namespace that owns the network
namespace, which is the host's. PrivateUsers=true puts the service in a child user namespace, so the
capability it holds there doesn't count. Separately, `systemctl edit` printed "Found modifications outside
of the staging area ... new contents are empty, not writing file". Anything typed below the `### Edits
below this comment will be discarded` marker is thrown away.

To avoid it: in the drop-in, set all of `AmbientCapabilities=CAP_NET_BIND_SERVICE`,
`CapabilityBoundingSet=CAP_NET_BIND_SERVICE` and `PrivateUsers=false`. Writing
`/etc/systemd/system/<unit>.service.d/override.conf` with a heredoc is less error-prone than
`systemctl edit`. Then run `daemon-reload` and `reset-failed` (the StartLimitBurst may have tripped), and
confirm with `ss -tlnp | grep :22`. For a fail2ban filter on a journal-backed service, fail2ban sees
`host ident[pid]: MESSAGE`, so anchor with `^%(__prefix_line)s` from common.conf, not a bare `^`.
## Sources
- ahands.org host: endlessh.service override.conf, /etc/fail2ban/filter.d/endlessh.conf

# nginx conf.d load order: `log_format` and `map_hash_bucket_size` must come before their first use
Adding a shared `conf.d/php2shell.conf` (maps plus a log_format) broke `nginx -t` twice. First:
`unknown log format "php2shell" in conf.d/air.conf:2`. `conf.d/*.conf` loads alphabetically, and a
log_format is looked up the moment an `access_log` names it, so it must already be defined. (Variables
from `map` are resolved after all files are read, so they can be defined in any order.) After renaming
it to `00-php2shell.conf`: `"map_hash_bucket_size" directive is duplicate in home.ahands.org.conf:1`.
The first `map` block locks in map_hash_bucket_size and map_hash_max_size with their defaults, and any
later setting then reports as a duplicate, even though it appears only once. It used to work only
because home.ahands.org.conf came before any file with a map.

To avoid it: put http-level shared definitions (log_format, map_hash_*, the maps) in a `00-` file, with
`map_hash_bucket_size` / `map_hash_max_size` at the very top. Keep them out of per-vhost files. Before
adding a file, run `grep -n 'map_hash\|log_format' /etc/nginx/conf.d/*.conf` to see what it will now load
in front of. Also: an `access_log` in a server{} block replaces every inherited access_log, so a
"global" extra log has to be added to each vhost.
## Sources
- ahands.org host: /etc/nginx/conf.d/00-php2shell.conf, home.ahands.org.conf, air.conf

# fail2ban failregex: an ungrouped `|` splits the regex, and the branch without <HOST> never bans
`failregex = ^<HOST> .* "(HEAD|GET) /\.aws|(cgi-bin|\.env|...|\.php).* 404 ` looks like "GET/HEAD to any
of these paths, with a 404". It's actually two separate patterns: `^<HOST> .* "(HEAD|GET) /\.aws` OR
`(cgi-bin|...).* 404 `. The second branch matches every scanner line but captures no host, so fail2ban
can't ban anything from it. The jail sat at 0 bans for months while only `/.aws` probes counted. POST was
also excluded, and that's how most PHP scanners probe. The same jails also had `findtime = 1` (one
second), which made it worse: fail2ban drops lines older than now-findtime, and nginx timestamps have
whole-second precision. Their `logpath = *.access.log` also skipped the busiest log, plain `access.log`.

To avoid it: wrap every alternation in `(?:...)` and anchor the whole request line, e.g.
`^<HOST> \S+ \S+ \[\] "(?:GET|HEAD|POST) [^"]*(?:a|b|c)[^"]*" 404\s`. The `\[\]` is where the date was
cut out. Write `\s` instead of a trailing space, which gets lost in copy-paste. Test with `fail2ban-regex
<log> <filter>` against a real log before trusting the jail: a 0-match result on a busy log means the
filter is broken. On ahands, these filters are symlinks into /root/prog/dotfiles. `sed -i` REPLACES a
symlink with an ordinary file unless you pass `--follow-symlinks`, so edit the target path (or use
`cat >`, which writes through the link).
## Sources
- ahands.org host: dotfiles host/ahands/fail2ban/filter/nginx-suspicious-paths.conf, jail/01-custom.conf

# M2 Air (Asahi) has no CPU die temperature: detect throttling another way
The fanless MacBook Air M2 under Asahi exposes only chassis-side hwmon temps (NAND, battery hotspot,
charge regulator, WiFi/BT module, NVMe), no CPU/SoC sensor. Waiting for a "CPU temp" curve to show the
throttle knee finds nothing, and the battery hotspot barely moves in a 3 minute run. `scaling_cur_freq`
is readable, but `cpuinfo_cur_freq` is root only, and frequency alone can stay pinned while the SoC is
power-capped.

To avoid it, measure throttling by effect: run fixed-work chunks and log throughput every second
(`sysbench cpu --report-interval=1`), and corroborate with P-cluster freq and the SMC `Heatpipe Power`
rail (power3 in `macsmc_hwmon`, roughly SoC package watts; it sags under a cap). Resolve hwmon nodes by
name/label, as the hwmon numbering changes between boots. Charging adds chassis heat, so record AC and
battery status with every run, and gate each phase on a cooldown.
## Sources
- air/bench: `bench.sh` (sampler), `compare.py` (`onset`)

# A green gate does not mean the binaries on disk are current — build before you replay

**Problem.** After editing Rust bin targets, the verification gate (fmt + clippy + test) passed —
but clippy and `cargo test` compile their own artifacts and do not necessarily relink the plain
`target/debug/<bin>` binaries. A live replay against the stale binary then "confirmed" the OLD
panic at OLD line numbers, making a landed fix look unfixed — or worse, validating a bug that was
already fixed. Observed in qbots Plan 75 T26: five tool binaries edited, gate green, direct-path
replay panicked at line numbers that no longer existed in the file; `cargo build -p <pkg> --bins`
(0.4 s relink) made the behavior current.

**How to avoid.** Run `cargo build -p <pkg> --bins` (or `cargo run`) before any live binary
replay after editing bin code. Sanity-check panic line numbers against the CURRENT file — a
traceback pointing at deleted code is the fingerprint of a stale binary. When a "RED" re-run
disagrees with the code you just wrote, suspect the artifact before the fix.

## Sources
- qbots: Plan 75 T26 (`crates/tools/src/bin/*`, tracker T25/T26 evidence rows) — 2026-12-05

# Piping a Rust CLI to `head` panics the PRODUCER on EPIPE — that exit 101 is not the tool's bug

**Problem.** `some_tool ... | head -3` exited 101 with `failed printing to stdout: Broken pipe
(os error 32)`: Rust's `println!` panics when the write end of the pipe is closed, and `head`
exits after N lines. The same binary with output redirected to a file exited 0 — verified with a
VALID input, proving it was the consumer's artifact, not the tool's. This burns verify cycles:
the panic looks like the tool's bug. The second half of the story matters too — in qbots T26,
chasing this phantom panic is what surfaced a REAL hang in the same input family (infinite
bounds: `x += step` never passes `x1 = inf`, so the sample loop never terminates; NaN bounds
print a silently empty map).

**How to avoid.** Verify exit codes with a file redirect, or capture the producer's stderr
separately from the consumer's pipeline. Treat "Broken pipe" panics as consumer artifacts. When
a panic turns out to be an artifact, ask what else the same input family can do — the scare is a
free fuzzing pass. Long-term fix for chatty tools: EPIPE-graceful stdout (filed as qbots T26-c,
outstanding).

## Sources
- qbots: Plan 75 T26 (compgaps/navinspect piped to head; T26-c follow-up) — 2026-12-05

# A `[1]+ Done` job line is not proof your background daemon died — check `kill -0` before you kill it

**Problem.** [OBSERVED 2026-12-17] A daemon was started as `daemon 2>&1 | grep -m1 "version" &`,
then a client test loop ran, then `kill $PID`. The output showed `[1]+ Done daemon …` and it was
read as "grep -m1 exited, the daemon died of SIGPIPE, the loop ran against nothing" — the loop was
rerun and a pitfall written saying so. A reproduction refuted it: the daemon (Rust, logging via
`tracing` to stderr) kept running and serving clients long after grep exited. Rust ignores SIGPIPE,
so a write to the closed pipe returns EPIPE, and `tracing-subscriber`'s fmt layer drops write errors
silently. The `Done` line was bash reporting the script's **own** `kill`, printed asynchronously
after it. (A daemon that logs with `println!`/`eprintln!` *would* die — the EPIPE panic in the entry
above — so the risk is real for some tools, just not this one.)

**How to avoid.** Don't infer process state from job-control chatter; ask the process. Check
`kill -0 $PID` (or `pgrep`) at the end of the test, *before* your own kill, and get a positive
signal from both sides (the server counted a client; the client logged that it used the server,
not a fallback). Prefer logging a daemon to a file over piping it into a filter: no EPIPE question
at all, and the full log is there afterwards. A graceful client fallback (no server → local input)
means a run can pass on nothing — assert which path ran.

## Sources
- glass: Plan 07 T7 (`glassd --fake | grep -m1` before a `glass-window` capture loop; misread `Done`, refuted by reproduction the same day) — 2026-12-17

# A `cargo test <filter>` that matches zero tests exits 0 — the count is the assertion

**Problem.** Six qbots Plan 75 Verify lines named a test filter and an implied green: T2
`carried`, T3 `health`, T5 `session_end`, T6 `jump`, T20 `health_event`, T24 `low_power`. Five
matched ZERO tests when written; the sixth matched 8 UNRELATED ones. `cargo test` prints
`0 passed` and still EXITS 0, so each was a false green — the workspace gate stayed green while
the task's own test did not exist. The worst member, `fsm.rs`'s `low_health_triggers_flee`, was
`assert_eq!(BehaviorState::Flee, BehaviorState::Flee)` under "For now, just verify the state
exists" — a tautology counted as evidence.

**How to avoid.** A Verify line is a NAMED TEST LIST plus an EXPECTED COUNT, never a bare filter:
"fewer than N means a test was not written." The count is the assertion — a 0-match run exits 0.
Name tests so the filter token is on the test NAME; a token that lives only in a doc comment
matches nothing. Read the run output for the new test names; exit 0 is not evidence. And a test
asserting a bound on the WRONG SIDE of the bug — or a value that satisfies the bound with the bug
present — cannot fail: `pitch <= 15.001` against a −75.96° target passed with the clamp deleted;
`pitch <= PITCH_CLAMP_DEG` against 2.52° was vacuous. Assert the value the geometry produces, or
the failure the fix removes.

## Sources
- qbots: `context/plans/75_reviewed_bugfixes.md` (:562-580, :668-680), tracker (:85, :88),
  `crates/brain/src/aim.rs` (:338-342, :385-388), `crates/brain/src/brains/q3/aim.rs`
  (:224-226) — Plan 75 T27 harvest (the tracker's T3-g assignment) — 2026-12-05

# One ambiguous "left/right is flipped" report overturned a correct default — A/B before you flip

> Fixed in place 2026-12-17: this entry first claimed the camera feed was mirrored and that the
> instructed stills were wrong. The opposite was true; that reversal is the lesson below.

In glass (head-coupled perspective), instructed stills ("raise your right hand", "move to your
left") had correctly shown the M2's FaceTime camera (`apple-isp`, Asahi) delivers unmirrored frames,
and the tracker negated image x to match. Later the user reported "the 3D scene has left/right
flipped". Fixed-eye renders proved the client's projection right, so the agent concluded the
published X sign was inverted, declared the camera mirrored, flipped the default and rewrote the
docs to match — all from one report whose mode (mouse, fake, live), motion and build were never
pinned down. The user then ran both settings live and found the original, unmirrored setting was
the correct one. One unverified report, plus a check that only proved a different layer right,
undid a correct finding and cost a round of commits and doc corrections.

Treat a "it's flipped" report as a hypothesis, not a finding. First make the setting switchable
(a config key plus a CLI override, so either answer is a flag, not code). Then A/B it live with the
person, same motion, both settings, and ask which is right, before changing any default or doc. Ask
exactly what they saw and in which mode. Prefer checks that need no left/right instruction (readable
text held to the camera shows mirroring at once). Proving one layer correct does not prove the
neighbouring layer wrong.

## Sources
- glass: `context/pitfalls.md` (same incident, project detail), `crates/glassd/src/main.rs` (default
  `mirrored = false`), `crates/glass-track/src/frames.rs` (`unmirror_pose`); commits 821bf08 (wrong
  flip), e10e48b (correction) — 2026-12-17

# wgpu: reconfiguring a surface while holding its frame destroys the frame — and winit hides X11 behind a missing WAYLAND_DISPLAY

A wgpu 31 client aborted on fullscreen toggles: `In Texture::create_view failed / Texture with
'<Surface Texture>' label has been destroyed`. Its `acquire()` called `surface.configure()` inside the
`CurrentSurfaceTexture::Suboptimal(t)` arm and returned `t`; `Surface::configure` destroys any
acquired texture (`wgpu-core-31.0.1/src/instance.rs:880`, `take_presentation` → `texture.destroy()`).
It only crashed on the user's machine: their tmux panes predated the Wayland session, so
`WAYLAND_DISPLAY` was unset and winit 0.30 silently chose X11/XWayland
(`winit-0.30.13/src/platform_impl/linux/mod.rs:734`), where Mesa reports every resize as
Suboptimal. ~1000 scripted toggles on native Wayland never saw Suboptimal at all. XWayland also
brought a guessed 1.58 scale factor, wrong for physical-size rendering.

Never `configure` while a `SurfaceTexture` is alive: on Suboptimal keep the frame, set a flag,
present, then reconfigure (Outdated/Lost return no frame, so reconfiguring there is fine). Log the
windowing backend at start-up. Prefer Wayland explicitly: wayland-client needs `WAYLAND_DISPLAY`
(`wayland-client-0.31.15/src/conn.rs:69`), so probe `$XDG_RUNTIME_DIR/wayland-*` with a connect, set
the variable before building the event loop, and use `EventLoop::builder().with_wayland()`; fall back
to `.with_x11()` with a logged reason. When a user's crash will not reproduce, diff environments
first — the backend line in their log was the whole answer. Reproduce X11 with `env -u WAYLAND_DISPLAY`.

## Sources
- glass: `examples/window/src/gpu.rs` (`acquire`, `after_present`), `examples/window/src/platform.rs`
  (`choose`); `context/wgpu.md`, `context/pitfalls.md`; commits c97c218, 4f2116e — 2026-12-17

# AI sprite animation: poses in words, results accepted by eye
Asked an image model (Qwen-Image-2.1) for a run cycle by describing each frame ("right leg forward,
left leg back…"). It returned near-copies with legs that did not alternate; the back view was
four copies of one pose. Alignment then made it worse: each frame was planted on its own feet and
centred on its own centre of mass, which removed the body's rise and fall and added sideways
jitter. Nothing measured a frame before it shipped — stills looked plausible, motion did not.
A second trap appeared once pose guides existed: a silhouette-overlap score happily accepted a
front-view run drawn **from behind** (2 of 3 candidates, and they scored higher), and a
"compare chest and cape colours" check failed to separate them (right 0.26, wrong 0.18) because a
short cape leaves the back as tunic-coloured as the front.

Avoid: give pose as a picture the harness renders itself (a mannequin in the character's colours),
repaint it by masked image-to-image in two gentle passes, and score every frame against the guide
it came from — the harness knows the intended pose, so no pose detector is needed. Keep frames
registered to the guide instead of re-centring them. Score what a silhouette cannot see with a
check that measures the actual difference (skin colour in the head area for facing), and validate
each new check on known right and wrong examples before trusting it. Generate several candidates
and select by score, but never paste a frame from one candidate into another's sheet without
checking it matches that sheet. Small held props (sword, shield) still flip between frames.
## Sources
- skills/image: `bin/hi-pose`, `bin/hi-anim`, `bin/hi-post` (cmd_score), `reference/calibration.md` (F23–F37), `reference/research.md` — 2026-12-13

# C++23 probe: mdspan syntax and sanitizer runtime assumptions

The first C++23 probe used `matrix(1, 0)`, but current C++23 `std::mdspan` exposes element access through `operator[]` (including multidimensional `matrix[1, 0]`). Compiling with `-std=c++23` alone did not catch the mistake; a real compile is needed. Also, `_FORTIFY_SOURCE=3` warns in unoptimized Debug builds, so fortification belongs in optimized configurations.

A second failure was environmental rather than source-related: GCC's `libasan.so` linker script named a missing versioned `/usr/lib64/libasan.so.8.0.0`. A successful compile did not mean ASan could link. Check the actual runtime with the compiler and use a working Clang runtime or install the missing package; never report a sanitizer configuration as validated when linking failed. Keep ASan/UBSan and TSan in separate build directories.

## How to avoid
Feature-probe the exact compiler and standard library before writing code that assumes a C++23 API. Enable fortification only for optimized builds. Inspect sanitizer linker inputs and run the resulting test binary; document unavailable runtimes rather than hiding them.

## Sources
- idtech: `tools/cpp23_probe.cpp` (`mdspan` access)
- idtech: `CMakeLists.txt`, `CMakePresets.json` (hardening and sanitizer configurations)

# BFG Linux helper scripts and dependency failures

The maintained RBDOOM-3-BFG `cmake-linux-*.sh` helpers remove and recreate the source tree's `build/` directory. Do not run those helpers in a shared or modified checkout; invoke CMake with an explicit out-of-tree build directory instead. The default Linux configuration also looks for DXC, ISPC, SDL2, and OpenAL development files. Disabling optional features can move the failure to the next missing dependency rather than produce a minimal build, so record the complete dependency set before changing options or installing packages.

## How to avoid
Read the upstream helper scripts before executing them. Use `cmake -S <source> -B <separate-build-dir>` and keep generated files outside the vendor checkout. Treat missing dependencies as an environment/setup decision, not as a reason to edit vendored source or install system packages without approval.

## Sources
- idtech: `vendor/idtech45/neo/cmake-linux-*.sh`, `vendor/idtech45/neo/CMakeLists.txt`

# Patch generation and isolated spike builds
Hand-writing unified-diff hunk counts can produce a corrupt patch even when the code change itself is trivial. Generate patches with `git diff` where possible and always run `git apply --check` before building. For engine experiments, apply patches only to a temporary source copy and keep the patch under version control outside `vendor/`; this preserves a clean upstream checkout and makes the experiment reproducible.

## Sources
- idtech: `games/idtech45-spike/patches/001-startup-smoke.patch`, `games/idtech45-spike/build.sh`, `scripts/build-engine.sh`

# Vulkan 2D HUD quads vanish when wound clockwise

A Vulkan graphics pipeline with `VK_CULL_MODE_BACK_BIT` and `VK_FRONT_FACE_COUNTER_CLOCKWISE` culls 2D HUD quads whose vertices are emitted in pixel order (origin top-left, y growing downward): in framebuffer space that winding reads as clockwise, so every HUD triangle is discarded and the screen looks empty even though the vertex data and draw call are correct. 3D geometry wound from its surface normal is unaffected. Disable culling (`VK_CULL_MODE_NONE`) for HUD/viewmodel-style 2D pipelines, or emit quads in counter-clockwise framebuffer order. Debug by drawing one full-screen quad first: if even that is invisible, suspect culling, viewport, or pipeline state before blaming vertex data.

## Sources
- idtech: `games/halo-plane-demo/src/main.cpp` (`makePipeline`, `HudBuilder`)

# Vulkan push-constant structs must follow std140 alignment

GLSL push-constant blocks use std140 layout: `vec3` members are 16-byte aligned. A packed C++ struct that places a `vec3` right after a `float` shifts every subsequent field (lightDir at 84 in C++ vs 96 in the shader, etc.), so the shader silently reads the wrong values — lighting, fog, and any flag read from the tail of the block garbage. The scene still "looked fine" because the misaligned reads produced plausible directions. Fix: pad the C++ struct to match std140 offsets, add a `static_assert(sizeof(...) == <block size>)`, and rename padding fields so a real flag never shares a name with a pad. `mat4`-first blocks are safe only if the first `vec3` starts at a 16-byte boundary.

## Sources
- idtech: `games/halo-plane-demo/src/main.cpp` (`WorldPush`), `games/halo-plane-demo/shaders/world.vert`, `games/halo-plane-demo/shaders/world.frag`

# Generic patched-build helpers need fixture tests

A reusable engine-build script that copies a vendor checkout, applies patches, and invokes CMake can fail in ways a single successful engine build does not expose: path resolution that `cd`s into files, Git porcelain flags that do not exist on the installed Git, and empty-array expansion under `set -u`. Validate the helper with a small fake vendor repository and a stubbed CMake before trusting it for real builds; include dirty-vendor refusal, bad-patch refusal, dry-run, and relative-path cases. Keep the real vendor checkout clean throughout.

## Sources
- idtech: `scripts/build-engine.sh`, `scripts/tests/build-engine.test.sh`
