# library-motion-lua

How the components of the kit's library (`@pencere/ui`) move: an app of one Lua file
(`src/program/app.lua`) and a page (`src/view/page.lua`), run by `pencere`:

```sh
pencere dev          # run it in this pane, and again when a file changes
pencere build        # one executable: dist/library-motion-lua
dist/library-motion-lua      # the view, in a terminal that hosts pencere views
pencere test         # the page's tests, under the host with no screen
```

- a list that moves its rows (`motion = true`): add a file and it fades in while the others slide down, drop
  one and it fades out where it was while the rest come up, and the ground of a row follows the pointer;
- a bar of progress whose fill follows its value (`id` and `motion = true`);
- a dialog that fades in and out as the theme's `moves` say (0.24 seconds, 8 points);
- a list that goes into another folder (`motion = { set = folder }`): the rows of the other folder are there at
  once, with none fading and the row of the same name not sliding;
- a tree and tiles that move as a list does, and a popover that goes out as it comes in;
- names that do not fit their row, which thin out over 22 points (the theme's `fade`) and end in no "…".

The host does the moving, frame by frame. Nothing moves under Reduce Motion.
