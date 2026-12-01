# Fork fixes

## Layout

- **Short last lines with `text-wrap: pretty`.** Ladybird understood the CSS setting but used its normal wrapping rules. It now tries moving text from the previous line when that makes the last line less abrupt without adding a line. [PR #40](https://github.com/geartentomushi/ladybird/pull/40)

## Performance

- **Rakuten loaded slowly.** When the page added or removed elements, Ladybird checked thousands of CSS `:has()` conditions, many of which could not be affected. It now uses features such as the changed elements' classes to narrow those checks, and still scans all conditions when needed. [PR #39](https://github.com/geartentomushi/ladybird/pull/39)
