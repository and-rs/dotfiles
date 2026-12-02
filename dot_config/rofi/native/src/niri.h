#pragma once

#include <cstdint>
#include <optional>
#include <string>
#include <vector>

struct Workspace {
	std::uint64_t index;
	std::string name;
	std::string output;
	std::optional<std::uint64_t> activeWindow;
	bool focused;
};

struct Window {
	std::uint64_t id;
	bool floating;
};

struct Output {
	std::string name;
	std::string make;
	std::string model;
};

struct NiriState {
	std::optional<std::vector<Workspace>> workspaces;
	std::optional<std::vector<Output>> outputs;
	std::optional<std::vector<Window>> windows;
};

NiriState readNiriState(bool includeWindows);
std::optional<bool> rofiLayerVisible();
std::string focusedOutput();
