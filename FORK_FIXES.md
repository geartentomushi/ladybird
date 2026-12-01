# Fork fixes

## Layout

- **Short last lines with `text-wrap: pretty`.** Ladybird understood the CSS setting but used its normal wrapping rules. It now tries moving text from the previous line when that makes the last line less abrupt without adding a line. [PR #40](https://github.com/geartentomushi/ladybird/pull/40)
