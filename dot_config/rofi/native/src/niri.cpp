#include "niri.h"

#include <poll.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <unistd.h>
#include <algorithm>
#include <array>
#include <cerrno>
#include <chrono>
#include <cstdlib>
#include <cstring>
#include <nlohmann/json.hpp>
#include <string_view>

namespace {
using Json = nlohmann::json;
using Clock = std::chrono::steady_clock;

// Every enabled mode can delay Rofi's first paint. Bound connect, send, and all replies together.
constexpr auto budget = std::chrono::milliseconds(50);
constexpr std::size_t maxReplySize = 8 * 1024 * 1024;

struct Socket {
	int fd = socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC | SOCK_NONBLOCK, 0);
	~Socket() {
		if (fd >= 0) {
			close(fd);
		}
	}
	Socket() = default;
	Socket(const Socket&) = delete;
	Socket& operator=(const Socket&) = delete;
};

bool waitFor(int fd, short events, Clock::time_point deadline) {
	pollfd item{fd, events, 0};
	while (Clock::now() < deadline) {
		const auto remaining =
		    std::chrono::ceil<std::chrono::milliseconds>(deadline - Clock::now());
		if (remaining.count() <= 0) {
			return false;
		}
		const int result = poll(&item, 1, static_cast<int>(remaining.count()));
		if (result >= 0 || errno != EINTR) {
			return result > 0 && (item.revents & events);
		}
	}
	return false;
}

bool connectToNiri(int fd, Clock::time_point deadline) {
	const char* path = std::getenv("NIRI_SOCKET");
	sockaddr_un address{};
	if (fd < 0 || !path || !*path || std::strlen(path) >= sizeof(address.sun_path)) {
		return false;
	}
	address.sun_family = AF_UNIX;
	std::strcpy(address.sun_path, path);
	if (connect(fd, reinterpret_cast<const sockaddr*>(&address), sizeof(address)) == 0) {
		return true;
	}
	if (errno != EINPROGRESS || !waitFor(fd, POLLOUT, deadline)) {
		return false;
	}
	int error = 0;
	socklen_t size = sizeof(error);
	return getsockopt(fd, SOL_SOCKET, SO_ERROR, &error, &size) == 0 && error == 0;
}

bool sendRequests(int fd, std::string_view message, Clock::time_point deadline) {
	while (!message.empty() && waitFor(fd, POLLOUT, deadline)) {
		const auto count = send(fd, message.data(), message.size(), MSG_NOSIGNAL);
		if (count > 0) {
			message.remove_prefix(count);
		} else if (count == 0 || (errno != EINTR && errno != EAGAIN && errno != EWOULDBLOCK)) {
			return false;
		}
	}
	return message.empty();
}

std::vector<Json> readReplies(const std::vector<std::string_view>& requests) {
	const auto expected = requests.size();
	std::vector<Json> replies(expected);
	std::string message;
	for (std::size_t i = 0; i < expected; ++i) {
		message += '"';
		message += requests[i];
		message += "\"\n";
	}
	const auto deadline = Clock::now() + budget;
	const Socket socket;
	if (!connectToNiri(socket.fd, deadline) || !sendRequests(socket.fd, message, deadline)) {
		return replies;
	}

	std::size_t index = 0;
	std::string pending;
	while (index < expected && waitFor(socket.fd, POLLIN, deadline)) {
		char buffer[4096];
		const auto count = recv(socket.fd, buffer, sizeof(buffer), 0);
		if (count < 0 && (errno == EINTR || errno == EAGAIN || errno == EWOULDBLOCK)) {
			continue;
		}
		if (count <= 0) {
			break;
		}
		const auto offset = pending.size();
		pending.append(buffer, count);
		std::size_t start = 0;
		for (auto end = pending.find('\n', offset); end != std::string::npos && index < expected;
		     end = pending.find('\n', start)) {
			if (end - start > maxReplySize) {
				return replies;
			}
			auto reply =
			    Json::parse(pending.begin() + start, pending.begin() + end, nullptr, false);
			if (const auto ok = reply.find("Ok"); ok != reply.end()) {
				if (auto value = ok->find(requests[index]); value != ok->end()) {
					replies[index] = std::move(*value);
				}
			}
			start = end + 1;
			++index;
		}
		pending.erase(0, start);
		if (pending.size() >= maxReplySize) {
			break;
		}
	}
	return replies;
}

std::string text(const Json& entry, const char* key) {
	if (const auto value = entry.find(key); value != entry.end() && value->is_string()) {
		return value->get<std::string>();
	}
	return {};
}

std::optional<std::uint64_t> number(const Json& entry, const char* key) {
	if (const auto value = entry.find(key); value != entry.end() && value->is_number_unsigned()) {
		return value->get<std::uint64_t>();
	}
	return std::nullopt;
}

std::optional<bool> flag(const Json& entry, const char* key) {
	if (const auto value = entry.find(key); value != entry.end() && value->is_boolean()) {
		return value->get<bool>();
	}
	return std::nullopt;
}
}  // namespace

NiriState readNiriState(bool includeWindows) {
	const auto replies = includeWindows ? readReplies({"Workspaces", "Outputs", "Windows"})
	                                    : readReplies({"Workspaces", "Outputs"});
	NiriState state;
	if (replies[0].is_array()) {
		auto& workspaces = state.workspaces.emplace();
		for (const auto& entry : replies[0]) {
			const auto index = number(entry, "idx");
			const auto focused = flag(entry, "is_focused");
			if (index && focused) {
				workspaces.push_back({*index, text(entry, "name"), text(entry, "output"),
				                      number(entry, "active_window_id"), *focused});
			}
		}
	}
	if (replies[1].is_object()) {
		auto& outputs = state.outputs.emplace();
		for (const auto& entry : replies[1]) {
			const auto logical = entry.find("logical");
			auto name = text(entry, "name");
			if (logical != entry.end() && logical->is_object() && !name.empty() &&
			    name.find_first_of(std::string_view("\0\r\n\x1f", 4)) == std::string::npos) {
				outputs.push_back({std::move(name), text(entry, "make"), text(entry, "model")});
			}
		}
		std::ranges::sort(outputs, {}, &Output::name);
	}
	if (includeWindows && replies[2].is_array()) {
		auto& windows = state.windows.emplace();
		for (const auto& entry : replies[2]) {
			const auto id = number(entry, "id");
			const auto floating = flag(entry, "is_floating");
			if (id && floating) {
				windows.push_back({*id, *floating});
			}
		}
	}
	return state;
}

std::optional<bool> rofiLayerVisible() {
	const auto replies = readReplies({"Layers"});
	if (!replies[0].is_array()) {
		return std::nullopt;
	}
	return std::ranges::any_of(
	    replies[0], [](const Json& layer) { return text(layer, "namespace") == "rofi"; });
}

std::string focusedOutput() {
	const auto replies = readReplies({"FocusedOutput"});
	return text(replies[0], "name");
}
