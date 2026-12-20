const TUNING = {
  # Light surfaces blend toward black, with stronger steps for muted text and borders.
  light_surface_steps: [0.02 0.05 0.10 0.16 0.66 0.72]

  # Dark surfaces lift HSL lightness and take a small tint from the accent.
  dark_surface_steps: [0.02 0.04 0.08 0.16 0.32 0.64]
  dark_tint: {base: 0.03 slope: 0.2 maximum: 0.16}

  # Diff backgrounds need a visible tint without overpowering the text.
  diff_tint: 0.25
  diff_lightness_step: 0.06

  # Skip hue and saturation tinting for near-neutral backgrounds.
  achromatic_cutoff: 0.01

  # Rec. 709 RGB weights and the light/dark split point.
  luminance_weights: [0.2126 0.7152 0.0722]
  lightness_threshold: 0.5

  # HSL hue is normalized to one full turn.
  hue_turn: 1.0
  hue_wrap: 0.5
  hue_channel_offset: (1 / 3)
  hue_sixth: (1 / 6)
  hue_half: 0.5
  hue_two_thirds: (2 / 3)
}

const SURFACE_NAMES = [surface0 surface1 surface2 surface3 surface4 surface5]

def parse-color [color: string] {
  let hex = ($color | str replace --regex '^#' '')

  if $hex !~ '^[0-9a-fA-F][0-9a-fA-F][0-9a-fA-F][0-9a-fA-F][0-9a-fA-F][0-9a-fA-F]$' {
    error make {msg: $"invalid RGB color: ($color)"}
  }
  0..2 | each {|channel|
    $hex
    | str substring (($channel * 2)..(($channel * 2) + 1))
    | $"0x($in)" # Keep hex bytes like 0b from being read as radix prefixes.
    | into int --radix 16
    | $in / 255
  }
}

def rgb-to-hsl [rgb: list<float>] {
  let max = ($rgb | math max)
  let min = ($rgb | math min)
  let lightness = ($max + $min) / 2

  if $max == $min {
    return {h: 0 s: 0 l: $lightness}
  }
  let delta = $max - $min
  let saturation = if $lightness > 0.5 {
    $delta / (2 - $max - $min)
  } else {
    $delta / ($max + $min)
  }
  let hue = if $max == $rgb.0 {
    (($rgb.1 - $rgb.2) / $delta + (if $rgb.1 < $rgb.2 { 6 } else { 0 })) / 6
  } else if $max == $rgb.1 {
    (($rgb.2 - $rgb.0) / $delta + 2) / 6
  } else {
    (($rgb.0 - $rgb.1) / $delta + 4) / 6
  }
  {h: $hue s: $saturation l: $lightness}
}

def hsl-channel [p: float q: float t: float] {
  let t = if $t < 0 {
    $t + $TUNING.hue_turn
  } else if $t > $TUNING.hue_turn {
    $t - $TUNING.hue_turn
  } else {
    $t
  }

  if $t < $TUNING.hue_sixth {
    $p + ($q - $p) * 6 * $t
  } else if $t < $TUNING.hue_half {
    $q
  } else if $t < $TUNING.hue_two_thirds {
    $p + ($q - $p) * 6 * ($TUNING.hue_two_thirds - $t)
  } else {
    $p
  }
}

def hsl-to-rgb [hsl: record] {
  let hue = ($hsl.h | into float)
  let saturation = ($hsl.s | into float)
  let lightness = ($hsl.l | into float)
  let q = if $lightness < 0.5 {
    $lightness * (1 + $saturation)
  } else {
    $lightness + $saturation - $lightness * $saturation
  }
  let p = 2 * $lightness - $q

  [
    (hsl-channel $p $q ($hue + $TUNING.hue_channel_offset))
    (hsl-channel $p $q $hue)
    (hsl-channel $p $q ($hue - $TUNING.hue_channel_offset))
  ]
}

def format-color [rgb: list<float>] {
  $rgb
  | each {|channel| $channel * 255 | math round }
  | each {|channel|
    $channel
    | into int
    | format number --no-prefix
    | get lowerhex
    | str replace --regex '^0x' ''
    | if ($in | str length) == 1 { $"0($in)" } else { $in }
  }
  | str join
  | $"#($in)"
}

def is-light [rgb: list<float>] {
  (($rgb.0 * $TUNING.luminance_weights.0) + ($rgb.1 * $TUNING.luminance_weights.1) + ($rgb.2 * $TUNING.luminance_weights.2)) > $TUNING.lightness_threshold
}

def surface-colors [bg: string accent: string] {
  let bg_rgb = (parse-color $bg)
  let accent_rgb = (parse-color $accent)

  if (is-light $bg_rgb) {
    return ($TUNING.light_surface_steps | enumerate | reduce -f {} {|surface result|
      let name = $SURFACE_NAMES | get $surface.index
      let shade = $bg_rgb | each {|channel| $channel * (1 - $surface.item) }
      $result | upsert $name (format-color $shade)
    })
  }

  let bg_hsl = (rgb-to-hsl $bg_rgb)
  let accent_hsl = (rgb-to-hsl $accent_rgb)
  let tint_profile = $TUNING.dark_tint

  $TUNING.dark_surface_steps | enumerate | reduce -f {} {|surface result|
    let name = $SURFACE_NAMES | get $surface.index
    let amount = $surface.item
    let value = $bg_hsl.l + $amount
    let lightness = if $value > 1 { 1 } else { $value }
    let tint_value = $tint_profile.base + $amount * $tint_profile.slope
    let tint = if $tint_value > $tint_profile.maximum { $tint_profile.maximum } else { $tint_value }
    let hue_distance = $accent_hsl.h - $bg_hsl.h
    let hue_distance = if $hue_distance > $TUNING.hue_wrap {
      $hue_distance - $TUNING.hue_turn
    } else if $hue_distance < (0 - $TUNING.hue_wrap) {
      $hue_distance + $TUNING.hue_turn
    } else {
      $hue_distance
    }
    let hsl = if $bg_hsl.s > $TUNING.achromatic_cutoff {
      let saturation_value = $bg_hsl.s + ($accent_hsl.s - $bg_hsl.s) * $tint
      {
        h: ($bg_hsl.h + $hue_distance * $tint)
        s: (if $saturation_value > 1 { 1 } else { $saturation_value })
        l: $lightness
      }
    } else {
      {h: $bg_hsl.h s: $bg_hsl.s l: $lightness}
    }

    $result | upsert $name (format-color (hsl-to-rgb $hsl))
  }
}

def diff-background [bg_hsl: record bg_light: bool accent: string] {
  let accent_hsl = (rgb-to-hsl (parse-color $accent))
  let lightness = if $bg_light {
    let value = $bg_hsl.l - $TUNING.diff_lightness_step
    if $value < 0 { 0 } else { $value }
  } else {
    let value = $bg_hsl.l + $TUNING.diff_lightness_step
    if $value > 1 { 1 } else { $value }
  }
  let saturation = $bg_hsl.s + ($accent_hsl.s - $bg_hsl.s) * $TUNING.diff_tint
  let hsl = {
    h: $accent_hsl.h
    s: (if $saturation > 1 { 1 } else { $saturation })
    l: $lightness
  }
  format-color (hsl-to-rgb $hsl)
}

def diff-backgrounds [bg: string red: string green: string] {
  let bg_rgb = (parse-color $bg)
  let bg_hsl = (rgb-to-hsl $bg_rgb)
  let bg_light = (is-light $bg_rgb)
  {
    diff_red_bg: (diff-background $bg_hsl $bg_light $red)
    diff_green_bg: (diff-background $bg_hsl $bg_light $green)
  }
}

def color-vec4 [color: string] {
  let channels = (
    parse-color $color
    | each {|channel| $channel | into string --decimals 6 }
    | str join ', '
  )
  "vec4(" + $channels + ", 1.0)"
}

def relative-luminance [rgb: list<float>] {
  $rgb | zip $TUNING.luminance_weights | each {|pair|
    let channel = $pair.0
    let linear = if $channel <= 0.04045 {
      $channel / 12.92
    } else {
      (($channel + 0.055) / 1.055) ** 2.4
    }
    $linear * $pair.1
  } | math sum
}

def contrast [first: float second: float] {
  let luminances = [$first $second] | sort
  ($luminances.1 + 0.05) / ($luminances.0 + 0.05)
}

# Keep the palette color when it is readable; otherwise move only its HSL lightness
# toward the contrasting end. Leave a small margin for rounding to hex.
def readable-lightness [color: record surface: list<float> target: float] {
  let background = (relative-luminance $surface)
  let minimum_contrast = 4.55
  if (contrast (relative-luminance (hsl-to-rgb $color)) $background) >= $minimum_contrast {
    return $color.l
  }

  mut from = $color.l
  mut to = $target
  for _ in 1..12 {
    let middle = ($from + $to) / 2
    let sample = ($color | update l $middle | hsl-to-rgb $in)
    if (contrast (relative-luminance $sample) $background) >= $minimum_contrast {
      $to = $middle
    } else {
      $from = $middle
    }
  }
  $to
}

# OpenCode reads 400 for agent indicators and 700 for our quiet focus fill.
def hue-scale [color: string bg: string surface: string] {
  let hsl = (rgb-to-hsl (parse-color $color))
  let background = (parse-color $bg)
  let target = if (is-light $background) { 0.0 } else { 1.0 }
  let anchor = (readable-lightness $hsl (parse-color $surface) $target)
  let rgb = (hsl-to-rgb ($hsl | update l $anchor))
  let foregrounds = [0.60 0.30 0.15 0.0] | each {|amount|
    let lightness = $anchor + ($target - $anchor) * $amount
    format-color (hsl-to-rgb ($hsl | update l $lightness))
  }
  let backgrounds = [0.22 0.44 0.72 0.84 1.0] | each {|amount|
    let mixed = $rgb | zip $background | each {|pair|
      $pair.0 + ($pair.1 - $pair.0) * $amount
    }
    format-color $mixed
  }
  $foregrounds | append $backgrounds | enumerate | reduce -f {} {|shade scale|
    $scale | insert ((($shade.index + 1) * 100) | into string) $shade.item
  }
}

def neutral-scale [bg: string surface: string] {
  let rgb = (parse-color $bg)
  let lightness = (rgb-to-hsl $rgb).l
  let gray = (format-color [$lightness $lightness $lightness])
  let ink = if (is-light $rgb) { "#404040" } else { "#bfbfbf" }
  hue-scale $ink $gray $surface
}

def main [mode: string color?: string accent?: string green?: string] {
  match $mode {
    'surfaces' => (surface-colors $color $accent | to json -r)
    'is-light' => (is-light (parse-color $color) | to json -r)
    'diff-backgrounds' => (diff-backgrounds $color $accent $green | to json -r)
    'vec4' => (color-vec4 $color)
    'hue-scale' => (hue-scale $color $accent ($green | default $accent) | to json -r)
    'neutral-scale' => (neutral-scale $color $accent | to json -r)
    _ => (error make {msg: $"unknown palette mode: ($mode)"})
  }
}
