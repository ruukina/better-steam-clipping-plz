// Runs inside the interface of a running Steam. With the action "add", it adds this app to the
// library and returns "added", "moved" or "present". With "remove", it removes the app and returns
// the removed app IDs.
(async ({ action, name, exe, startDir, icon, artwork, windows, texts }) => {
  const apps = SteamClient.Apps;
  const pause = (ms) => new Promise((done) => setTimeout(done, ms));
  const details = (id) =>
    new Promise((done, fail) => {
      const timer = setTimeout(() => fail(new Error(`${texts.noDetails} ${id}`)), 5000);
      const handle = apps.RegisterForAppDetails(id, (found) => {
        clearTimeout(timer);
        // Sometimes handle is only available after this function returns.
        setTimeout(() => handle.unregister());
        done({
          name: found.strDisplayName,
          exe: found.strShortcutExe,
          startDir: found.strShortcutStartDir,
        });
      });
    });
  const path = (text) => {
    const bare = text.replace(/^"|"$/g, "");
    return windows ? bare.toLowerCase() : bare;
  };

  // The SetShortcut functions do not report a result, so read the values back to check.
  const point = async (id) => {
    apps.SetShortcutExe(id, `"${exe}"`);
    apps.SetShortcutStartDir(id, startDir);
    for (let i = 0; i < 15; i++) {
      const now = await details(id);
      if (now.name === name && path(now.exe) === path(exe) && now.startDir === startDir) return;
      await pause(200);
    }
    throw new Error(texts.notAccepted);
  };

  const list = () => appStore.allApps.filter((app) => app.app_type === 1 << 30);
  const shortcuts = [];
  for (const app of list()) {
    shortcuts.push({ id: app.appid, ...(await details(app.appid)) });
  }

  if (action === "remove") {
    const ids = shortcuts
      .filter((shortcut) => shortcut.name === name || path(shortcut.exe) === path(exe))
      .map((shortcut) => shortcut.id);
    ids.forEach((id) => apps.RemoveShortcut(id));
    for (let i = 0; list().some((app) => ids.includes(app.appid)); i++) {
      if (i === 25) throw new Error(texts.notRemoved);
      await pause(200);
    }
    return ids;
  }

  if (shortcuts.some((shortcut) => path(shortcut.exe) === path(exe))) return "present";
  const moved = shortcuts.find((shortcut) => shortcut.name === name);
  if (moved) {
    await point(moved.id);
    return "moved";
  }

  const id = await apps.AddShortcut(name, exe, startDir, "");
  try {
    // AddShortcut ignores the name and uses the name of the executable.
    apps.SetShortcutName(id, name);
    apps.SetShortcutIcon(id, icon);
    await point(id);
    for (const { kind, png } of artwork) {
      await apps.SetCustomArtworkForApp(id, png, "png", kind);
    }
  } catch (error) {
    apps.RemoveShortcut(id);
    throw error;
  }
  return "added";
})
