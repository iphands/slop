#include <array>
#include <atomic>
#include <concepts>
#include <cstddef>
#include <exception>
#include <expected>
#include <format>
#include <mdspan>
#include <optional>
#include <print>
#include <span>
#include <string>
#include <string_view>
#include <thread>
#include <type_traits>
#include <variant>

namespace {

template <std::integral T> consteval T twice(T value) { return value * 2; }

std::expected<int, std::string> answer(bool succeed) {
  if (succeed) {
    return 42;
  }
  return std::unexpected(std::string("not available"));
}

} // namespace

int run() {
  static_assert(twice(21) == 42);

  std::optional<int> maybe = 42;
  if (!maybe || *maybe != 42) {
    return 1;
  }

  auto result = answer(true)
                    .and_then([](int value) -> std::expected<int, std::string> {
                      return value + 1;
                    })
                    .transform([](int value) { return value * 2; });
  if (!result || *result != 86) {
    return 2;
  }

  auto failure = answer(false).or_else(
      [](const std::string &error) -> std::expected<int, std::string> {
        return std::unexpected(error);
      });
  if (failure) {
    return 3;
  }

  std::variant<int, std::string> state = 7;
  int visited = 0;
  try {
    visited = std::visit(
        [](const auto &value) -> int {
          if constexpr (std::is_integral_v<std::decay_t<decltype(value)>>) {
            return value;
          } else {
            return static_cast<int>(value.size());
          }
        },
        state);
  } catch (const std::bad_variant_access &) {
    return 4;
  }
  if (visited != 7) {
    return 4;
  }

  std::array<int, 4> values{1, 2, 3, 4};
  std::span<int> span(values);
  std::mdspan<int, std::extents<std::size_t, 2, 2>> matrix(values.data());
  if (span.size() != 4 || matrix[1, 0] != 3) {
    return 5;
  }

  std::string text = "idtech";
  std::string_view view(text);
  if (view != "idtech") {
    return 6;
  }

  const auto formatted = std::format("idtech:{:d}", 4);
  if (formatted != "idtech:4") {
    return 7;
  }

  std::atomic<bool> stopped{false};
  {
    std::jthread worker([&stopped](std::stop_token token) {
      while (!token.stop_requested()) {
        std::this_thread::yield();
      }
      stopped.store(true, std::memory_order_release);
    });
    worker.request_stop();
  }
  if (!stopped.load(std::memory_order_acquire)) {
    return 8;
  }

  std::print("C++23 probe passed: {}\n", formatted);
  return 0;
}

int main() {
  try {
    return run();
  } catch (const std::exception &) {
    return 9;
  }
}
