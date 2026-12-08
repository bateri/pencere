# Changelog

All notable changes to the `pencere-images` crate are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the crate follows
[semantic versioning](https://semver.org/).

## [Unreleased]

## [0.5.0] - 2026-12-08

### Added

- The crate: the decoders of PNG, JPEG, SVG and PDF, and the limits they are read under, which were
  `pencere-sandbox`'s and read the same.
- `thumbnail::info` and `thumbnail::thumbnail`: what a picture is, and a PNG of it that fits a box and a
  view takes, made of a file larger than a view takes.
- `pdf::Document::text`: the lines of a page of a PDF, with where each letter begins.
