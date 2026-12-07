# pencere-images

The decoders of the pictures and documents that [pencere](https://github.com/bateri/pencere)'s views
and programs read: PNG, JPEG, SVG and PDF, each a library in Rust, and the limits they are read under.

A view shows the pictures a page names with them (through `pencere-sandbox`), and a program that makes
a thumbnail of a file or reads the text of a PDF reads with the same code, so that a picture is taken or
refused the same way in both. A file here is bytes someone sent: the size a decoder will take is checked
from the header before one pixel is made, and a decoder's panic on a file is that file's being
unreadable.

- `decode` reads PNG and JPEG (a photograph's orientation applied), parses an SVG, and shrinks a
  raster to a size.
- `pdf` opens a PDF (`pdf` feature, on by default): the size of each page, a page drawn at any size,
  and `Document::text`, the lines of a page with where each letter begins. It reads nothing of the
  machine: no font of it, no file the PDF names, no link.
- `thumbnail` tells what a picture is (`info`) and makes a PNG of it that fits a box (`thumbnail`),
  under the wider limits of a program and holding the result to a view's.

It depends on the decoders (`png`, `zune-jpeg`, `resvg`, `hayro`) and on no platform, no WebAssembly
runtime and no font library of the machine (`make check`).

## License

Apache-2.0 — see [LICENSE](LICENSE).
