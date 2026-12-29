// Whether Aniko uses the internet.

import { toggle } from "./ui.js";
import { group, line } from "./settingparts.js";

const ABOUT = "Nothing goes to the internet: Aniko uses what it has here (your list, downloads, covers seen) and list changes wait. Other devices at home still work.";

export const network = ({ all, save }) =>
  group("Internet", null, line("Offline mode", ABOUT, toggle(all.settings.offline, "Offline mode", (isOn) => save({ offline: isOn }))));
