# mdbook-cairo

An mdBook 0.5 preprocessor for the [Cairo Book](https://github.com/cairo-book/cairo-book).

It rewrites each chapter as follows:

- `{{#label name}}` marks a listing. Listings are numbered `<chapter>-<n>` within each top-level chapter. The marker is removed and the rest of its line is kept.
- `{{#ref name}}` becomes the number of the listing labelled `name`.
- `{{#chap slug}}` becomes the number of the chapter whose title, lowercased with spaces replaced by `-`, is `slug`.
- `// TAG: ...` lines inside code blocks are removed, including the hidden `# // TAG` form that `{{#rustdoc_include}}` produces. [cairo-listings](https://github.com/enitrat/cairo-listings) reads these tags.

An unknown `{{#ref}}` or `{{#chap}}`, or a duplicate label, fails the build.

```toml
[preprocessor.cairo]
after = ["links"]
```
