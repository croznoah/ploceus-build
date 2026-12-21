# To do on real hardware

The research browser's sandbox has only been type-checked for these platforms,
not run. See "Research browser" in README.md for how it's set up.

- [ ] **Windows: check the browser runs sandboxed**
  1. Put `ploceus_browser.dll` next to `ploceus-build.exe`, run the app and open a
     page in the Browser tab.
  2. The app's stderr must not show `[browser] running without Chromium's sandbox`.
  3. In Process Explorer, the Integrity column shows the `ploceus_browser.exe`
     page processes as Untrusted (or AppContainer).

- [ ] **macOS: check the browser runs sandboxed**
  1. Run the app and open a page in the Browser tab.
  2. The app's stderr must not show `[browser] running without Chromium's sandbox`.
  3. In Activity Monitor (View → Columns → Sandbox), the `Ploceus Browser Helper`
     processes show Yes.
  4. Before a public release, the helper apps also need signing and notarizing
     with the app.
