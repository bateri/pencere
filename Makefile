.PHONY: setup fmt check check-heavy check-linux check-timing audit luau dist dist-linux dist-macos dist-sums runner release-prepare rehearse

# Installs the TypeScript half's dependencies from the lockfile. The only
# target that reaches the network.
setup:
	npm ci

fmt:
	cargo fmt --all
	cargo fmt --manifest-path kit/guest/Cargo.toml --all
	npx prettier --write .

# The gate: both halves, formatted, linted, type-checked and tested, and the
# specification's examples checked against its fixtures. The TypeScript half is
# built before the Rust tests run, because the stand-in host's tests start programs
# that import `@pencere/sdk`, which they run from its build. It does not install
# anything, so it never reaches the network, and it needs no toolchain for WebAssembly:
# the sandbox's tests that run the interpreter are `check-heavy`'s.
check:
	@test -d node_modules || { echo "check: node_modules is missing, run 'make setup' first"; exit 1; }
	node tools/check-spec.mjs
	@for name in LICENSE NOTICE; do for dir in sdk/typescript host/rust wire program kit/view kit/editor kit/images kit/sandbox kit/drive host/tui cli; do cmp -s $$name $$dir/$$name || { echo "check: $$dir/$$name is not the repository's $$name"; exit 1; }; done; done
	@for dir in kit/sandbox; do cmp -s kit/wit/view.wit $$dir/wit/view.wit || { echo "check: $$dir/wit/view.wit is not the interface in kit/wit/view.wit (a published crate cannot read outside itself, so it carries a copy: cp kit/wit/view.wit $$dir/wit/view.wit)"; exit 1; }; done
	@diff -r kit/luau/licenses kit/sandbox/licenses >/dev/null || { echo "check: kit/sandbox/licenses is not a copy of kit/luau/licenses (the crate carries the licences of what is built into its interpreter)"; exit 1; }
	@grep -q '^license = "Apache-2.0 AND OFL-1.1"$$' kit/drive/Cargo.toml && ls kit/drive/fonts/*OFL* >/dev/null 2>&1 && ls kit/drive/fonts/Inter-LICENSE.txt >/dev/null 2>&1 || { echo "check: kit/drive carries faces under the SIL OFL 1.1 (kit/drive/fonts) and the licence files that go with them: its license has to say Apache-2.0 AND OFL-1.1"; exit 1; }
	$(MAKE) --no-print-directory audit
	npx tsc -b
	cargo fmt --all -- --check
	cargo fmt --manifest-path kit/guest/Cargo.toml --all -- --check
	cargo clippy --workspace --all-targets -- -D warnings
	# What the tests that start cargo build (the example program, the `pencere` command) is built
	# first, as they build it, and no cargo is alive while the tests run: a `cargo test` holds cargo's
	# locks while its tests run, and a cargo a test starts then waits for it for ever — and, the
	# package cache being shared, so does every other checkout's.
	cargo build --quiet -p containers-rust
	cargo build --quiet -p pencere-cli
	# The workspace's tests run under cargo-nextest (`brew install cargo-nextest`), which builds them
	# and then runs them with no cargo alive, every test binary at once and each test in a process of
	# its own, its standard input none — no terminal, as on a runner: a test of an app with no
	# terminal would otherwise ask the terminal make runs in for a view. The same tests took 215 s
	# one binary after another and 78 s so. The stand-in host's end-to-end tests are the exception:
	# they build the example apps once for the process that runs them (`OnceLock`) in directories
	# they share, so one process each would build them over one another; they run as before, by
	# tools/cargo-test.mjs, in one process.
	@command -v cargo-nextest >/dev/null 2>&1 || { echo "check: cargo-nextest is missing — brew install cargo-nextest"; exit 1; }
	cargo nextest run --workspace --all-targets -E 'not binary_id(pencere-fake-host::e2e)'
	node tools/cargo-test.mjs -p pencere-fake-host --test e2e
	# The features of `pencere-drive`: the pictures of a page (`shot`), which nothing of the workspace
	# asks for, with no font of the system's — a picture made with no font is the same bytes on every
	# system, and the one checked in is what it is held to — and a program in the same process
	# (`program`), which the workspace's tests ask for. Linted as a terminal links the crate (with
	# none), with the pictures alone and with both; tested with both.
	cargo clippy -p pencere-drive --all-targets -- -D warnings
	cargo clippy -p pencere-drive --features shot --all-targets -- -D warnings
	cargo clippy -p pencere-drive --all-features --all-targets -- -D warnings
	node tools/cargo-test.mjs -p pencere-drive --all-features --all-targets
	# The features `compiler` and `pdf` of the sandbox, the drive and the terminal (`pencere-tui`) are
	# on by default and a terminal that has no use for them takes them off: `compiler` off for
	# `precompile` (the interpreter compiled by the build, which has to be asked for: with neither the
	# build says so) and `pdf` off, linted, and the sandbox's tests with them off. (A package's tests
	# are built with the features its dev-dependencies ask for, so the terminal's own are not run so:
	# `check-heavy` runs the example built with them off in a pty.)
	cargo clippy -p pencere-sandbox --no-default-features --features precompile --all-targets -- -D warnings
	cargo clippy -p pencere-drive --no-default-features --features precompile,program,shot --all-targets -- -D warnings
	cargo clippy -p pencere-tui --no-default-features --features precompile -- -D warnings
	node tools/cargo-test.mjs -p pencere-sandbox --no-default-features --features precompile --lib
	if cargo check --quiet -p pencere-sandbox --no-default-features 2>&1 | grep -q "needs the .precompile. feature"; then :; else echo "check: a sandbox with neither \`compiler\` nor \`precompile\` builds, or fails without saying which to turn on"; exit 1; fi
	# The command built without its terminal (`--no-default-features`: the smaller runner, an app of
	# which takes its `fallback` where no terminal hosts its view), linted and tested by itself, as it
	# is built; the other kind is what everything above builds.
	cargo clippy -p pencere-cli --no-default-features --all-targets -- -D warnings
	node tools/cargo-test.mjs -p pencere-cli --no-default-features --all-targets
	cargo build --quiet -p pencere-cli
	npx prettier --check .
	npx vitest run --passWithNoTests

# check-timing runs the tests that drive a page under the host with no screen with every call of
# the page held to the floor's 250 ms (CALL_MS=125 for half of it), the least a host gives a page and
# so what an author writes it to (a terminal gives more), and the gate of a runner does not
# (.github/workflows/check.yml sets PENCERE_CALL_MS: the wall clock of a busy runner is no measure of
# the page). It is not part of the gate: it measures the machine as much as the page, so run it on
# one at rest.
CALL_MS ?= 250
check-timing:
	cargo build --quiet -p containers-rust
	cargo build --quiet -p pencere-cli
	PENCERE_CALL_MS=$(CALL_MS) node tools/cargo-test.mjs -p pencere-drive -p pencere-test --all-features --all-targets -- --ignored

# The rules of the kit that are not the compiler's: what each crate may depend on, and that the
# interpreter in the repository is the one its sources build. They are the layers of the kit:
# the engine knows nothing of the wire or of a terminal, the editor knows the engine and the text, the
# sandbox knows the engine, the wire (for the size of a message and the rule of a link), the runtime
# and regular expressions (for the rules of an editor's indent), the drive knows the engine, the
# editor, the sandbox and the messages of a program and its view (for the program of a page under its
# host with no screen; the program library itself only when a test asks for it, `program`) and
# nothing of a platform or a font. (The fonts of a PDF are the sandbox's alone, past `hayro`: the
# renderer of its pages, which holds the substitutes for the fonts a PDF does not carry and
# looks for none on the machine.) The command,
# which is the runner copied into every app, links the kit through `pencere-tui` alone (its feature
# `terminal`, on by default: the app's page drawn in the terminal it is started in, with the
# interpreter compiled by the build and no code generator in the file) and the runner built without it
# links none of it; it hosts nothing otherwise (the host crate is linked for its
# `apps` module alone, which does no I/O: `pencere dist` writes an app.json and reads it back by the
# rule every terminal reads it by); its library (the Lua runtime with the
# rest of the command) is shared with the runner of an app's tests alone, which has no terminal of
# its own to link (it hosts the view under no terminal).
audit:
	@fail=0; \
	if [ "$$(cargo tree -p pencere-view -e normal --depth 1 --prefix none | tail -n +2 | sed 's/ .*//' | sort -u)" != "taffy" ]; then echo "audit: pencere-view depends on something besides the layout crate (taffy) — the page engine depends on its layout crate alone"; fail=1; fi; \
	if cargo tree -p pencere-view -e normal --prefix none | tail -n +2 | grep -E "^(pencere-|containers-|objc2|dispatch2|block2|metal|wgpu|winit)"; then echo "audit: pencere-view links to a crate of this repository or a platform library"; fail=1; fi; \
	if grep -rnE "objc2|dispatch2|block2|wgpu|winit|pencere_(wire|host|sandbox)" kit/view/src | grep -v ":[[:space:]]*//"; then echo "audit: a platform call or a crate of this repository is named in the source of pencere-view"; fail=1; fi; \
	if [ -n "$$(cargo tree -p pencere-editor -e normal --depth 1 --prefix none | tail -n +2 | sed 's/ .*//' | sort -u | grep -vxE 'pencere-view|ropey|unicode-segmentation|regex')" ]; then echo "audit: pencere-editor depends on something besides the page engine, the rope, the boundaries of characters and regular expressions (pencere-view, ropey, unicode-segmentation, regex)"; fail=1; fi; \
	if cargo tree -p pencere-editor -e normal --prefix none | tail -n +2 | grep -E "^(pencere-(wire|host|sandbox)|containers-|wasmtime|objc2|dispatch2|block2|metal|wgpu|winit|fontdb|rustybuzz|ttf-parser|harfrust|skrifa|read-fonts|swash|fontconfig|freetype|font-types|cosmic-text) "; then echo "audit: pencere-editor links a platform library, a WebAssembly runtime, a font library or a crate of the terminal side — the editor's text is measured by the host, through the engine"; fail=1; fi; \
	if [ -n "$$(cargo tree -p pencere-images -e normal --depth 1 --prefix none | tail -n +2 | sed 's/ .*//' | sort -u | grep -vxE 'png|zune-jpeg|zune-core|resvg|hayro')" ]; then echo "audit: pencere-images depends on something besides the decoders of the images and documents it reads (png, zune-jpeg, zune-core, resvg, hayro)"; fail=1; fi; \
	if cargo tree -p pencere-images -e normal --prefix none | tail -n +2 | grep -E "^(pencere-|containers-|wasmtime|taffy|objc2|dispatch2|block2|metal|wgpu|winit|fontdb|fontconfig|freetype) "; then echo "audit: pencere-images links a crate of this repository, a WebAssembly runtime, a platform library or a font library of the machine — it reads bytes and knows no window, no renderer and no terminal"; fail=1; fi; \
	if cargo tree -p pencere-sandbox -e normal --prefix none | tail -n +2 | grep -E "^(pencere-editor|ropey) "; then echo "audit: pencere-sandbox links the editor or its rope — a page reads an editor's text through the copy the host posts it (pencere_view::edit::TextSnapshot), and the sandbox knows the engine alone"; fail=1; fi; \
	if cargo tree -p pencere-sandbox -e normal --prefix none | tail -n +2 | grep -E "^(pencere-host|containers-|objc2|dispatch2|block2|metal|wgpu|winit)"; then echo "audit: pencere-sandbox links to a crate of this repository past the page engine and the wire, or to a platform library — the sandbox depends on the engine, the wire (for the size of a message and the rule of a link), the runtime and regular expressions alone"; fail=1; fi; \
	if grep -rnE "objc2|dispatch2|block2|wgpu|winit|pencere_host" kit/sandbox/src | grep -v ":[[:space:]]*//"; then echo "audit: a platform call or a crate of the terminal's is named in the source of pencere-sandbox"; fail=1; fi; \
	if [ -n "$$(cargo tree -p pencere-drive -e normal --depth 1 --prefix none | tail -n +2 | sed 's/ .*//' | sort -u | grep -vxE 'pencere-view|pencere-editor|pencere-sandbox|pencere-wire|serde_json')" ]; then echo "audit: pencere-drive depends on something besides the engine, the editor, the sandbox, and the messages of a program and its view with their values (pencere-view, pencere-editor, pencere-sandbox, pencere-wire, serde_json)"; fail=1; fi; \
	if cargo tree -p pencere-drive -e normal --prune hayro --prefix none | tail -n +2 | grep -E "^(pencere-host|containers-|objc2|dispatch2|block2|metal|wgpu|winit|fontdb|fontdue|rustybuzz|ttf-parser|harfrust|skrifa|read-fonts|swash|fontconfig|freetype|font-types|cosmic-text) "; then echo "audit: pencere-drive links a crate of the terminal side, a platform library or a font library — the host measures and draws a page's text, the drive does neither"; fail=1; fi; \
	if grep -rnE "objc2|dispatch2|block2|wgpu|winit|pencere_host" kit/drive/src | grep -v ":[[:space:]]*//"; then echo "audit: a platform call or a crate of the terminal side is named in the source of pencere-drive"; fail=1; fi; \
	if [ -n "$$(cargo tree -p pencere-tui -e normal --depth 1 --prefix none | tail -n +2 | sed 's/ .*//' | sort -u | grep -vxE 'pencere-view|pencere-sandbox|pencere-drive|pencere|unicode-width|miniz_oxide')" ]; then echo "audit: pencere-tui depends on something besides the engine, the sandbox (for its image formats), the drive of a page, the program library, the widths of characters and the deflate of the pixels it sends (pencere-view, pencere-sandbox, pencere-drive, pencere, unicode-width, miniz_oxide)"; fail=1; fi; \
	if cargo tree -p pencere-tui -e normal --prune hayro --prefix none | tail -n +2 | grep -E "^(pencere-host|containers-|objc2|dispatch2|block2|metal|wgpu|winit|fontdb|fontdue|rustybuzz|ttf-parser|harfrust|fontconfig|freetype|cosmic-text) "; then echo "audit: pencere-tui links the session crate (pencere-host), a platform library or a font library past the one the drive's pictures are drawn with (swash and what it sits on: skrifa, read-fonts, font-types) — a terminal that draws pictures draws the letters of them in the faces of its own machine, and no library looks for or shapes them here"; fail=1; fi; \
	if grep -rnE "objc2|dispatch2|block2|wgpu|winit|pencere_host" host/tui/src | grep -v ":[[:space:]]*//"; then echo "audit: a platform call or the session crate (pencere_host) is named in the source of pencere-tui"; fail=1; fi; \
	if cargo tree -p containers-rust --no-default-features --features precompile -e normal --prefix none | tail -n +2 | grep -E "^(hayro|cranelift-codegen|wasmtime-internal-cranelift) "; then echo "audit: a terminal built with the features compiler and pdf off links the PDF reader or the code generator — the features of pencere-tui, pencere-drive and pencere-sandbox do not reach each other, or a crate takes one of them with its defaults"; fail=1; fi; \
	if cargo tree -p pencere-sandbox -e build --prefix none | tail -n +2 | grep -E "^wasmtime "; then echo "audit: the sandbox, built with its defaults, has the code generator as a dependency of its build too — the one that compiles the interpreter for a build with no \`compiler\` is asked for by \`precompile\` alone, and \`compiler\` must not reach it (\`wasmtime?/cranelift\`)"; fail=1; fi; \
	if cargo tree --workspace -e normal -i wasmtime --depth 1 --prefix none | tail -n +2 | grep -vE "^pencere-sandbox "; then echo "audit: the WebAssembly runtime is linked by a crate other than pencere-sandbox — one door to it"; fail=1; fi; \
	if cargo tree --workspace -e normal -i hayro --depth 1 --prefix none | tail -n +2 | grep -vE "^pencere-images "; then echo "audit: the PDF renderer (hayro) is linked by a crate other than pencere-images — the formats and limits of images and documents are that crate's, the same in every terminal and in the programs that make a thumbnail"; fail=1; fi; \
	for decoder in $$(cargo tree --workspace -e normal --prefix none | grep -E "^(png|zune-jpeg|resvg) v" | sed 's/ (.*//; s/ v/@/' | sort -u); do \
		if cargo tree --workspace -e normal -i $$decoder --depth 1 --prefix none | tail -n +2 | grep -vE "^(pencere-images|pencere-sandbox|resvg|usvg|tiny-skia|image|hayro-syntax|vello_common|vello_cpu) "; then echo "audit: the $$decoder decoder is linked by a crate other than pencere-images (and the sandbox, which draws an SVG with resvg) — the formats and limits of images are that crate's, the same in every terminal"; fail=1; fi; \
	done; \
	if cargo tree --workspace -e normal -i image --depth 1 --prefix none | tail -n +2 | grep -vE "^(libsui|hayro) "; then echo "audit: the image crate is linked by something other than libsui and hayro — libsui has it for the icons of a Windows executable, which the command never writes, and hayro for a PNG it does not use; nothing else that shows a picture links it"; fail=1; fi; \
	if cargo tree --workspace -e normal -i libsui --depth 1 --prefix none | tail -n +2 | grep -vE "^pencere-cli "; then echo "audit: libsui is linked by a crate other than pencere-cli — it is how the command writes an app into an executable, and no library has a use for it"; fail=1; fi; \
	if cargo tree -p pencere-cli --no-default-features -e normal --prefix none | tail -n +2 | grep -E "^(pencere-(sandbox|view|drive|tui)|wasmtime|taffy|objc2|dispatch2|block2|metal|wgpu|winit) "; then echo "audit: the pencere command built without its terminal links the kit, a terminal's crate or a platform library — that runner is the small one, a program that uses the program library and hosts nothing; the host crate alone is let in, for the rule dist reads and checks an app.json by, and the decoders of images and PDFs (pencere-images), for the thumbnails and the text a program asks for"; fail=1; fi; \
	if cargo tree -p pencere-cli -e normal --prune pencere-tui --prefix none | tail -n +2 | grep -E "^(pencere-(sandbox|view|drive)|wasmtime|taffy|objc2|dispatch2|block2|metal|wgpu|winit) "; then echo "audit: the pencere command links the kit or a platform library otherwise than through pencere-tui (its feature terminal) — the terminal's screen is the one door the runner has to them"; fail=1; fi; \
	if cargo tree -p pencere-cli -e normal --prefix none | tail -n +2 | grep -E "^(cranelift-codegen|wasmtime-internal-cranelift) "; then echo "audit: the pencere command with its terminal links the code generator — the interpreter is compiled by the build (precompile), and the runner is copied into every app: pencere-tui is taken with default-features = false"; fail=1; fi; \
	if cargo tree -p pencere-test -e normal --prefix none | tail -n +2 | grep -qE "^pencere-tui "; then echo "audit: the runner of an app's tests links the terminal's screen — it hosts the view under no terminal, and takes the command's library without its feature terminal"; fail=1; fi; \
	if cargo tree -p pencere-cli -e normal --prefix none | tail -n +2 | grep -qE "^pencere-host "; then if grep -rnE "pencere_host::(session|sandbox|theme|icon|bundle)" cli/src | grep -v ":[[:space:]]*//"; then echo "audit: the pencere command uses more of the host crate than its apps module — it hosts no view"; fail=1; fi; fi; \
	if cargo tree --workspace -e normal -i pencere-cli --depth 1 --prefix none | tail -n +2 | grep -vE "^pencere-test "; then echo "audit: a crate other than pencere-test depends on the library of the pencere command — it is the command's insides, which only the runner of an app's tests shares (the two are released together)"; fail=1; fi; \
	if cargo tree -p pencere-sandbox -e normal --prune hayro --prefix none | tail -n +2 | grep -E "^(fontdb|rustybuzz|ttf-parser|harfrust|skrifa|read-fonts|swash|fontconfig|freetype|font-types)"; then echo "audit: pencere-sandbox links to a font or text-shaping library past hayro — an SVG draws shapes and no words, and no font is loaded for it; a PDF draws words with the fonts it carries and the substitutes hayro holds"; fail=1; fi; \
	if cargo tree -p pencere-sandbox -e normal --prefix none | tail -n +2 | grep -E "^(fontdb|rustybuzz|ttf-parser|harfrust|swash|fontconfig|freetype|font-kit|cosmic-text) "; then echo "audit: pencere-sandbox links a library that looks for the fonts of the machine (fontdb, fontconfig, freetype, font-kit) or shapes text — a page is drawn in the same letters wherever it is shown"; fail=1; fi; \
	if grep -rnE "std::(fs|net|process)\b|File::open|TcpStream" kit/sandbox/src --exclude="*_tests.rs" | grep -v ":[[:space:]]*//"; then echo "audit: the sandbox reads a file, opens a connection or runs a program — the only door it has to the bundle is Assets, which the host gives"; fail=1; fi; \
	if [ "$$(sh kit/luau/inputs.sh)" != "$$(cat kit/sandbox/luau/inputs.sha256 2>/dev/null)" ]; then echo "audit: kit/sandbox/luau/luau.wasm is not built from the sources of kit/luau and the interface in kit/wit/view.wit as they are now — make luau rebuilds it"; fail=1; fi; \
	test $$fail = 0

# The tools that build the interpreter's component (`kit/guest`: `cbindgen` and `componentize`),
# with rustup's `stable` toolchain. Its linker finds its LLVM through the toolchain's library
# directory, which rustup's own proxies put in the environment and a PATH that Homebrew's rustc
# comes first in does not: it is put there here.
GUEST_BIN = $(shell dirname "$$(rustup which --toolchain stable cargo 2>/dev/null)" 2>/dev/null)
GUEST_CARGO = PATH="$(GUEST_BIN):$$PATH" DYLD_FALLBACK_LIBRARY_PATH="$(dir $(GUEST_BIN))lib" $(GUEST_BIN)/cargo

# The slow half of the gate: what runs the interpreter. It runs every test `make check` leaves out
# (`#[ignore = "heavy: ..."]`: the sandbox against the interpreter, with the scripts of the
# examples). `luau` (Docker) is not part of it.
check-heavy:
	cargo build --quiet -p containers-rust
	# The command with and without its terminal, as a person gets either: the tests of the terminal
	# make an app of each and run it in a pty. The two are one executable of one name, so the second is
	# kept under a name of its own, and the first built again (it is the command the tests find).
	cargo build --quiet -p pencere-cli --no-default-features
	cp target/debug/pencere target/debug/pencere-no-terminal
	cargo build --quiet -p pencere-cli
	node tools/cargo-test.mjs --workspace --all-targets -- --ignored
	node tools/cargo-test.mjs -p pencere-drive --all-features --lib -- --ignored shot_tests in_process_tests
	# With `compiler` and `pdf` off and `precompile` on: the interpreter is the one the build compiled.
	# The sandbox and the drive run it in their tests, and the terminal in a pty, in the example built
	# with them so (and built again with the defaults after, as the tests above leave it).
	node tools/cargo-test.mjs -p pencere-sandbox --no-default-features --features precompile --lib -- --ignored
	node tools/cargo-test.mjs -p pencere-drive --no-default-features --features precompile,program,shot --lib -- --ignored
	cargo build --quiet -p containers-rust --no-default-features --features precompile
	cargo build --quiet -p pencere-cli
	node tools/cargo-test.mjs -p pencere-tui --test live -- --ignored
	cargo build --quiet -p containers-rust
	$(GUEST_CARGO) clippy --manifest-path kit/guest/Cargo.toml --all-targets -- -D warnings

# The interpreter of the scripting language (`kit/sandbox/luau/luau.wasm`): Luau, the bridge that
# gives a script the page interface, and the preludes that are the language's side of it
# (`kit/luau`), as a component. It is built in wasi-sdk's own container (the image, the release of
# Luau and its digest are pinned in `kit/luau/pins`; nothing is installed on this machine but
# Docker) and kept in the repository, so that building and `make check` need no toolchain for
# WebAssembly. Whenever the interface (`kit/wit/view.wit`) or any of what the module is built from
# changes, it is built again here — `make check` fails, naming this target, while it is not — and
# the scripts people wrote do not: they run on whatever the interpreter has become.
LUAU_WORK = kit/guest/target/luau
LUAU_OUT = kit/sandbox/luau
luau:
	@command -v rustup >/dev/null 2>&1 || { echo "luau: rustup is missing (the tools that make the component are built with its stable toolchain)"; exit 1; }
	@if ! command -v docker >/dev/null 2>&1 || ! docker info >/dev/null 2>&1; then \
		echo "SKIPPED: Docker is missing or the daemon does not answer — make luau could not run"; exit 78; fi
	@set -e; . ./kit/luau/pins; \
	mkdir -p $(LUAU_WORK); \
	archive=$(LUAU_WORK)/luau-$$LUAU_VERSION.tar.gz; \
	digest() { shasum -a 256 "$$1" | cut -d' ' -f1; }; \
	if [ ! -f "$$archive" ] || [ "$$(digest "$$archive")" != "$$LUAU_SHA256" ]; then \
		curl -fsSL -o "$$archive" "https://github.com/luau-lang/luau/archive/refs/tags/$$LUAU_VERSION.tar.gz"; fi; \
	[ "$$(digest "$$archive")" = "$$LUAU_SHA256" ] || { echo "luau: the archive of Luau $$LUAU_VERSION is not the one pinned in kit/luau/pins (sha256 $$LUAU_SHA256)"; exit 1; }; \
	rm -rf $(LUAU_WORK)/src $(LUAU_WORK)/out $(LUAU_WORK)/bindings; \
	mkdir -p $(LUAU_WORK)/src; \
	tar -xzf "$$archive" -C $(LUAU_WORK)/src --strip-components=1; \
	$(GUEST_CARGO) run -q --manifest-path kit/guest/Cargo.toml -p cbindgen -- kit/wit view $(LUAU_WORK)/bindings; \
	docker run --rm --user "$$(id -u):$$(id -g)" -v "$(CURDIR)/kit/luau":/luau:ro -v "$(CURDIR)/$(LUAU_WORK)":/work \
		"$$WASI_SDK_IMAGE" sh /luau/build.sh /work/src /work/bindings /work/out; \
	$(GUEST_CARGO) run -q --manifest-path kit/guest/Cargo.toml -p componentize -- $(LUAU_WORK)/out/luau-core.wasm $(LUAU_OUT)/luau.wasm; \
	sh kit/luau/inputs.sh >$(LUAU_OUT)/inputs.sha256; \
	ls -l $(LUAU_OUT)/luau.wasm

# check-linux runs the tests of the command on Linux (musl, as the Linux executables are built), in
# the image `make dist` builds in, for each kind of runner. The image is this machine's architecture
# (CHECK_ARCH=x86_64 for the other, under emulation). The build is kept in a volume of its own
# (`docker volume rm pencere-linux-test-<arch>` when the disk is wanted). The image has no perl on
# purpose (a build that wants it must fail here), so `shasum`, which a test asks for, is a stand-in
# over `sha256sum`. CHECK_SRC names the tree it tests (a copy, to go on editing meanwhile). It is no
# part of `check`: CI runs the gate on Linux. Needs Docker.
CHECK_SRC ?= $(CURDIR)
CHECK_ARCH ?= $(shell uname -m | sed 's/arm64/aarch64/')
check-linux:
	@if ! command -v docker >/dev/null 2>&1 || ! docker info >/dev/null 2>&1; then \
		echo "SKIPPED: Docker is missing or the daemon does not answer - make check-linux could not run"; exit 78; fi
	@case $(CHECK_ARCH) in x86_64) platform=linux/amd64 ;; aarch64) platform=linux/arm64 ;; \
		*) echo "check-linux: no container platform for $(CHECK_ARCH)"; exit 2 ;; esac; \
	image=pencere-linux:$(DIST_RUST)-$(CHECK_ARCH); \
	docker build -q --platform $$platform -t $$image -f $(DIST_DOCKERFILE) tools/linux >/dev/null && \
	docker run --rm --init --platform $$platform -v "$(CHECK_SRC)":/w -v pencere-linux-cargo:/usr/local/cargo/registry \
		-v pencere-linux-test-$(CHECK_ARCH):/t -e CARGO_TARGET_DIR=/t $$image \
		sh -c 'printf "%s\n" "#!/bin/sh" "shift 2" "exec sha256sum \"\$$@\"" >/usr/local/bin/shasum && chmod +x /usr/local/bin/shasum && \
			cargo test --locked -p pencere-cli && cargo test --locked -p pencere-cli --no-default-features'

# The executables of the `pencere` command, for the four targets (macOS on Apple silicon and Intel,
# Linux musl on arm64 and x86_64), in dist/ with SHA256SUMS: what a release of the command carries,
# and what `pencere build --target` fetches. `make dist` is the rehearsal of a release, on this
# machine: the Linux ones are built in Docker (tools/linux), the macOS ones here; each is run where
# this machine can run it, and the example app is made with it and run against the stand-in
# terminal (tools/dist.sh is the how). It is not what is released: the release workflow builds the
# files that are, one runner for each system, with `dist-linux`, `dist-macos` and `dist-sums`.
# Needs Docker and the Apple targets of rustup's toolchain (`rustup target add x86_64-apple-darwin`).
DIST_VERSION = $(shell sed -n 's/^version = "\(.*\)"/\1/p' cli/Cargo.toml | head -n 1)
DIST_DOCKERFILE = tools/linux/Dockerfile
DIST_RUST = $(shell sed -n 's/^FROM rust:\([0-9]*\.[0-9]*\)-.*/\1/p' $(DIST_DOCKERFILE))
DIST_TOOLCHAIN ?= stable
DIST_ENV = DIST_VERSION='$(DIST_VERSION)' DIST_TOOLCHAIN='$(DIST_TOOLCHAIN)' DIST_IMAGE=pencere-linux:$(DIST_RUST) \
	DIST_DOCKERFILE='$(DIST_DOCKERFILE)'
dist:
	@local_rust=$$(rustc --version | sed -n 's/^rustc \([0-9]*\.[0-9]*\).*/\1/p'); \
	if [ "$$local_rust" != "$(DIST_RUST)" ]; then \
		echo "dist: local rustc $$local_rust, image rust:$(DIST_RUST) — bring the FROM line of $(DIST_DOCKERFILE) to the local version"; exit 1; fi
	@if ! command -v docker >/dev/null 2>&1 || ! docker info >/dev/null 2>&1; then \
		echo "SKIPPED: Docker is missing or the daemon does not answer — make dist could not run"; exit 78; fi
	$(DIST_ENV) tools/dist.sh

# The parts of `dist` that the release workflow runs, each on the machine that suits it: one Linux
# executable (ARCH=x86_64 or aarch64) in a container of that architecture, the two macOS ones
# (DIST_TOOLCHAIN names the rustup toolchain; the workflow's is the one the gate runs with), and
# SHA256SUMS once the eight are in dist/.
dist-linux:
	@test -n "$(ARCH)" || { echo "usage: make dist-linux ARCH=<x86_64|aarch64>"; exit 2; }
	$(DIST_ENV) tools/dist.sh linux $(ARCH)

dist-macos:
	$(DIST_ENV) tools/dist.sh macos

dist-sums:
	$(DIST_ENV) tools/dist.sh sums

# The runner of one target (TARGET, one of the four above), built from this checkout into OUT
# (target/runners/pencere-<target>), for an app built with a pencere that has no release:
# `pencere build --target TARGET --runner OUT`. It is built and checked as the executable of a
# release is (Linux in Docker, macOS on Apple silicon), without the rest of a release. KIND=no-terminal
# makes the runner without the terminal in it (target/runners/pencere-no-terminal-<target>), for
# `pencere build --no-terminal --runner OUT`.
runner:
	@test -n "$(TARGET)" || { echo "usage: make runner TARGET=<target> [OUT=<file>] [KIND=no-terminal]"; exit 2; }
	$(DIST_ENV) tools/dist.sh runner $(TARGET) "$(OUT)" $(KIND)

# Releasing a line (RELEASING.md). LINE is one of the lines in tools/lines.mjs: sdk-typescript
# (@pencere/sdk), crates (the eight crates, one version) or cli (the pencere command). A release is
# the commit of release-prepare, pushed to main: the release workflow checks and builds it while the
# gate's run of that push goes on, tags and drafts it once that run is green, and publishes it when
# a maintainer approves.
#
# release-prepare sets the version(s) and dates the changelog(s); nothing is committed.
release-prepare:
	@test -n "$(LINE)" -a -n "$(VERSION)" || { echo "usage: make release-prepare LINE=<line> VERSION=<x.y.z>"; exit 2; }
	node tools/release.mjs prepare $(LINE) $(VERSION)

# rehearse runs the checks of a release of the prepared line, on any branch. It changes nothing.
rehearse:
	@test -n "$(LINE)" || { echo "usage: make rehearse LINE=<line>"; exit 2; }
	node tools/release.mjs rehearse $(LINE)
