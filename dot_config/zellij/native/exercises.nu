def main [exercise: string = ""] {
	if $exercise != "" and $exercise not-in ["1" "2" "3" "4"] {
		error make {msg: "Usage: just zellij_test [1|2|3|4]"}
	}

	cd ($env.FILE_PWD | path join ../../..)

	let native = "dot_config/zellij/native"

	let filter = if $exercise == "" { "unification_tests::" } else { $"unification_tests::ex($exercise)_" }
	let failure_output = if $exercise == "" { "never" } else { "immediate" }

	(
		just nix cargo nextest run
		--locked
		--manifest-path ($native | path join Cargo.toml)
		--bin pane_keys
		--run-ignored all
		--no-fail-fast
		--no-tests fail
		--cargo-quiet
		--failure-output $failure_output
		--final-status-level none
		$filter
	)
}
