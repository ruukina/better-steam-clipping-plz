// 켜져 있는 Steam의 화면 안에서 실행된다. action이 "add"면 이 앱을 라이브러리에 넣고
// "added", "moved", "present" 가운데 하나를, "remove"면 빼고 뺀 앱 번호들을 돌려준다.
(async ({ action, name, exe, startDir, icon, artwork, windows }) => {
  const apps = SteamClient.Apps;
  const pause = (ms) => new Promise((done) => setTimeout(done, ms));
  const details = (id) =>
    new Promise((done, fail) => {
      const timer = setTimeout(() => fail(new Error(`no details of ${id}`)), 5000);
      const handle = apps.RegisterForAppDetails(id, (found) => {
        clearTimeout(timer);
        // handle은 이 함수가 끝난 뒤에야 쓸 수 있을 때가 있다.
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

  // SetShortcut 함수들은 결과를 알려 주지 않으므로 값을 다시 읽어 확인한다.
  const point = async (id) => {
    apps.SetShortcutExe(id, `"${exe}"`);
    apps.SetShortcutStartDir(id, startDir);
    for (let i = 0; i < 15; i++) {
      const now = await details(id);
      if (now.name === name && path(now.exe) === path(exe) && now.startDir === startDir) return;
      await pause(200);
    }
    throw new Error("the change was not accepted");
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
      if (i === 25) throw new Error("the app was not removed");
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
    // AddShortcut은 이름을 무시하고 실행 파일의 이름을 쓴다.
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
