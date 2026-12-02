#include "menu.h"

#include <iostream>

namespace {
std::string escapeMarkup(std::string_view label) {
	std::string result;
	for (char c : label) {
		switch (c) {
			case '&':
				result += "&amp;";
				break;
			case '<':
				result += "&lt;";
				break;
			case '>':
				result += "&gt;";
				break;
			case '\0':
			case '\x1f':
			case '\n':
			case '\r':
				result += ' ';
				break;
			default:
				result += c;
		}
	}
	return result;
}
}  // namespace

void metadata(std::string_view key, std::string_view value) {
	std::cout << '\0' << key << '\x1f' << value << '\n';
}

void menu(std::string_view prompt) {
	metadata("no-custom", "true");
	metadata("markup-rows", "true");
	metadata("prompt", prompt);
}

std::string labelMarkup(std::string_view label) {
	return "<span font=\"SF Pro 11\" rise=\"0pt\">" + escapeMarkup(label) + "</span>";
}

void row(std::string_view label,
         std::string_view info,
         unsigned icon,
         bool disabled,
         bool showIcon,
         bool showText) {
	if (disabled) {
		std::cout << "<span alpha=\"50%\">";
	}
	if (showIcon) {
		// Match the optical baselines of Phosphor Bold 14 and SF Pro 11.
		std::cout << "<span font=\"Phosphor-Bold 14\" rise=\"-2.875pt\">&#x" << std::hex << icon
		          << std::dec << ";</span>";
	}
	if (showIcon && showText) {
		std::cout << "  ";
	}
	if (showText) {
		std::cout << labelMarkup(label);
	}
	if (disabled) {
		std::cout << "</span>";
	}
	std::cout << '\0' << "info" << '\x1f' << info;
	if (disabled) {
		std::cout << "\x1f"
		             "nonselectable"
		             "\x1f"
		             "true"
		             "\x1f"
		             "active"
		             "\x1f"
		             "true";
	}
	std::cout << '\n';
}
