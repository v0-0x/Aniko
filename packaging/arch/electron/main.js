// The Aniko of before 3.0.70 ran in Electron, and opens this after its update.
const { app } = require("electron");
require("node:child_process").spawn("/usr/bin/aniko", { detached: true, stdio: "ignore" }).unref();
app.exit();
