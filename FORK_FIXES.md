# Ladybird fork fixes

## Performance

- **Rakuten loaded slowly** ([PR #39](https://github.com/geartentomushi/ladybird/pull/39)). When the page added or removed elements, Ladybird checked thousands of CSS `:has()` conditions, many of which could not be affected. It now uses features such as the changed elements' classes to narrow those checks, and still scans all conditions when needed.
