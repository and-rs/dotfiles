mod flash;
mod pane_keys;
mod plugin;

use plugin::Plugin;
use zellij_tile::prelude::*;

register_plugin!(Plugin);
