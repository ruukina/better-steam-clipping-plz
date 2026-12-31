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

  // The app takes no gamepad input, so controllers move the mouse. This covers the controllers that
  // are connected now. The app works without it, so errors are ignored.
  const mouse = "template://controller_neptune_mouse.vdf";
  const eachController = async (id, change) => {
    for (let index = 0; index < 16; index++) {
      try {
        const layout = await SteamClient.Input.GetConfigForAppAndController(id, index);
        if (layout?.nControllerType) change(index, layout.URL);
      } catch {}
    }
  };
  const useMouse = (id) =>
    eachController(id, (index, layout) => {
      if (!layout.startsWith("default://")) return;
      SteamClient.Input.SetSelectedConfigForApp(id, index, mouse, false, 0);
    });
  const forgetMouse = (id) =>
    eachController(id, (index, layout) => {
      if (layout === mouse) SteamClient.Input.ClearSelectedConfigForApp(id, index, 0);
    });

  // Steam also lists the apps of other PCs signed in to the same account, for Remote Play. This PC
  // has the ID 0.
  const isHere = (app) => {
    const clients = app.per_client_data ?? [];
    return clients.length === 0 || clients.some((client) => client.clientid === "0");
  };
  const list = () => appStore.allApps.filter((app) => app.app_type === 1 << 30 && isHere(app));
  const shortcuts = [];
  for (const app of list()) {
    shortcuts.push({ id: app.appid, ...(await details(app.appid)) });
  }

  if (action === "remove") {
    const ids = shortcuts
      .filter((shortcut) => shortcut.name === name || path(shortcut.exe) === path(exe))
      .map((shortcut) => shortcut.id);
    for (const id of ids) {
      await forgetMouse(id);
      apps.RemoveShortcut(id);
    }
    for (let i = 0; list().some((app) => ids.includes(app.appid)); i++) {
      if (i === 25) throw new Error(texts.notRemoved);
      await pause(200);
    }
    return ids;
  }

  const present = shortcuts.find((shortcut) => path(shortcut.exe) === path(exe));
  if (present) {
    await useMouse(present.id);
    return "present";
  }
  const moved = shortcuts.find((shortcut) => shortcut.name === name);
  if (moved) {
    await point(moved.id);
    await useMouse(moved.id);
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
  await useMouse(id);
  return "added";
})
