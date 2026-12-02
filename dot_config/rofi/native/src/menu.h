#pragma once

#include "process.h"

#include <filesystem>
#include <string>
#include <string_view>

void metadata(std::string_view key, std::string_view value);
void menu(std::string_view prompt);
std::string labelMarkup(std::string_view label);
void row(std::string_view label,
         std::string_view info,
         unsigned icon,
         bool disabled = false,
         bool showIcon = true,
         bool showText = true);

int desktop(const std::filesystem::path& executable);
int power(const Arguments& args);
