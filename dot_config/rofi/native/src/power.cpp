#include "menu.h"

#include <algorithm>
#include <array>
#include <iostream>
#include <ranges>
#include <stdexcept>

namespace {
struct Choice {
	std::string_view id;
	std::string_view label;
	unsigned icon;
};

constexpr std::array choices{
    Choice{"shutdown", "Shut down", 0xE036}, Choice{"reboot", "Reboot", 0xE036},
    Choice{"suspend", "Suspend", 0xE53E},    Choice{"hibernate", "Hibernate", 0xE0CC},
    Choice{"logout", "Log out", 0xE5DE},     Choice{"lockscreen", "Lock screen", 0xE308},
};

Arguments parseChoices(std::string_view values) {
	if (values.empty()) {
		throw std::invalid_argument("Power action list cannot be empty.");
	}
	Arguments result;
	for (const auto& value : std::views::split(values, '/')) {
		std::string id(value.begin(), value.end());
		if (std::ranges::find(choices, id, &Choice::id) == choices.end()) {
			throw std::invalid_argument("Unknown power action: " + id);
		}
		result.push_back(std::move(id));
	}
	return result;
}

int action(const std::string& id, bool dryRun) {
	if (dryRun) {
		std::cerr << "Selected: " << id << '\n';
		return 0;
	}
	if (id == "lockscreen" || id == "logout") {
		Arguments command{"loginctl", id == "lockscreen" ? "lock-session" : "terminate-session"};
		if (const auto session = env("XDG_SESSION_ID"); !session.empty()) {
			command.push_back(session);
		}
		return runAction(std::move(command));
	}
	return runAction({"systemctl", id == "shutdown" ? "poweroff" : id});
}
}  // namespace

int power(const Arguments& args) {
	Arguments allowed{"shutdown", "reboot", "suspend", "hibernate", "logout", "lockscreen"};
	Arguments confirmations{"reboot", "shutdown", "logout"};
	bool dryRun = false;
	bool icons = true;
	bool text = true;
	std::string selection;
	for (auto arg = args.begin(); arg != args.end(); ++arg) {
		if (*arg == "--dry-run") {
			dryRun = true;
		} else if (*arg == "--no-symbols") {
			icons = false;
		} else if (*arg == "--no-text") {
			text = false;
		} else if (*arg == "--symbols" || *arg == "--text") {
			continue;
		} else if (arg->starts_with("--choices=") || arg->starts_with("--confirm=") ||
		           arg->starts_with("--choose=") || *arg == "--choices" || *arg == "--confirm" ||
		           *arg == "--choose") {
			const auto equal = arg->find('=');
			const auto option = arg->substr(0, equal);
			std::string value;
			if (equal != std::string::npos) {
				value = arg->substr(equal + 1);
			} else if (++arg != args.end()) {
				value = *arg;
			} else {
				throw std::invalid_argument("Missing value for " + option);
			}
			if (option == "--choices") {
				allowed = parseChoices(value);
			} else if (option == "--confirm") {
				confirmations = parseChoices(value);
			} else {
				if (!selection.empty()) {
					throw std::invalid_argument("Specify one power selection.");
				}
				selection = "power:" + value;
			}
		} else if (selection.empty() && !arg->starts_with('-')) {
			selection = *arg;
		} else {
			throw std::invalid_argument("Unexpected power argument: " + *arg);
		}
	}
	if (!icons && !text) {
		throw std::invalid_argument("Cannot disable both symbols and text.");
	}
	const auto state = env("ROFI_RETV");
	if (state == "0") {
		selection.clear();
	} else if (state == "1") {
		selection = env("ROFI_INFO");
	} else if (!state.empty()) {
		return 0;
	}
	if (selection.empty()) {
		menu("Power");
		for (const auto& id : allowed) {
			const auto choice = std::ranges::find(choices, id, &Choice::id);
			row(choice->label, "power:" + id, choice->icon, false, icons, text);
		}
		return 0;
	}
	if (selection == "confirm:cancel") {
		return 0;
	}
	const bool confirmed = selection.starts_with("confirm:");
	if (confirmed || selection.starts_with("power:")) {
		selection.erase(0, selection.find(':') + 1);
	}
	const auto choice = std::ranges::find(choices, selection, &Choice::id);
	if (choice == choices.end() || std::ranges::find(allowed, selection) == allowed.end()) {
		throw std::invalid_argument("Invalid power selection: " + selection);
	}
	const bool needsConfirmation =
	    std::ranges::find(confirmations, selection) != confirmations.end();
	if (confirmed && !needsConfirmation) {
		throw std::invalid_argument("Unexpected confirmation for " + selection);
	}
	if (!confirmed && needsConfirmation) {
		menu("Are you sure");
		row("Yes, " + std::string(choice->label), "confirm:" + selection, choice->icon, false,
		    icons, text);
		row("No, cancel", "confirm:cancel", 0xE138, false, icons, text);
		return 0;
	}
	return action(selection, dryRun);
}
