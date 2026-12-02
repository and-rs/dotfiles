#include "capture.h"
#include "menu.h"

#include <algorithm>
#include <array>
#include <cstdlib>
#include <fstream>
#include <iostream>
#include <stdexcept>

namespace {
std::string quote(std::string_view path) {
	std::string result = "'";
	for (char c : path) {
		if (c == '\'') {
			result += "'\\''";
		} else {
			result += c;
		}
	}
	return result + "'";
}

void launch(const std::filesystem::path& executable, const Arguments& args) {
	std::filesystem::path cache = env("XDG_CACHE_HOME");
	if (cache.empty()) {
		cache = std::filesystem::path(env("HOME")) / ".cache";
	}
	std::filesystem::path state = env("ROFI_LAST_MODE_FILE");
	if (state.empty()) {
		state = cache / "rofi" / "last-mode";
	}
	std::string initial;
	if (args.empty()) {
		std::ifstream(state) >> initial;
	} else {
		initial = args.front();
	}
	constexpr std::array tabs{"drun", "desktop", "calc", "power"};
	if (std::ranges::find(tabs, initial) == tabs.end()) {
		initial = "drun";
	}

	std::string plugins = (executable.parent_path() / "plugins").string();
	if (const auto extra = env("ROFI_PLUGIN_PATH"); !extra.empty()) {
		plugins += ':' + extra;
	}
	setenv("ROFI_PLUGIN_PATH", plugins.c_str(), 1);
	setenv("ROFI_LAST_MODE_FILE", state.c_str(), 1);
	const auto command = quote(executable.string());
	Arguments rofi{"rofi",
	               "-show",
	               initial,
	               "-modes",
	               "drun,desktop:" + command + " desktop,calc,power:" + command +
	                   " power --choices=shutdown/reboot/suspend/hibernate/logout",
	               "-no-drun-show-actions"};
	if (!args.empty()) {
		rofi.insert(rofi.end(), args.begin() + 1, args.end());
	}
	exec(std::move(rofi));
}
}  // namespace

int main(int argc, char** argv) {
	try {
		if (argc > 1) {
			const std::string_view command = argv[1];
			if (command == "power") {
				return power(Arguments(argv + 2, argv + argc));
			}
			if (command == "screenshot") {
				return screenshot(Arguments(argv + 2, argv + argc));
			}
			if (command == "record") {
				return recording(Arguments(argv + 2, argv + argc));
			}
			if (command == "desktop" || command == "launch") {
				const auto executable = std::filesystem::read_symlink("/proc/self/exe");
				if (command == "desktop") {
					return desktop(executable);
				}
				launch(executable, Arguments(argv + 2, argv + argc));
			}
		}
		std::cerr << "Usage: rofi_menu launch [tab] | desktop | power [OPTIONS] | screenshot "
		             "TARGET | record start TARGET AUDIO | record stop\n";
		return 2;
	} catch (const std::exception& error) {
		std::cerr << "rofi_menu: " << error.what() << '\n';
		return 1;
	}
}
