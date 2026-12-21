// TODO(ex4): Remove this entry point when the resident plugin owns the overlay.
mod flash;

use flash::Flash;
use zellij_tile::prelude::*;

register_plugin!(Flash);
