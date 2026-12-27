// Someone's page on AniList: their numbers, what they and those they follow
// are up to, their favorites, and who follows whom.

import {
  ago, api, attempt, choices, el, empty, fill, filled, filledIcon, grid, icon, iconButton, loading, menu, onHold,
  picture, plural, query, state, tabs, toast, word,
} from "./ui.js";
import { address, isManga, mediaMenu, posters } from "./cards.js";
import { many } from "./charts.js";
import { overArt } from "./media.js";

/** From how many characters on a post is cut off. */
const LONG = 400;

const pageOf = (name) => "#/profile/" + encodeURIComponent(name);
const outside = (url) => window.open(url, "_blank", "noopener");

// --- the activity ------------------------------------------------------------------

function heart(one) {
  const button = el("button.heart", { type: "button" });
  const show = () => {
    const label = one.isLiked ? "Unlike" : "Like";
    button.setAttribute("aria-label", `${label} · ${plural(one.likes, "like")}`);
    button.setAttribute("aria-pressed", String(one.isLiked));
    button.title = `${label} · ${plural(one.likes, "like")}`;
    button.classList.toggle("on", one.isLiked);
    fill(button, one.isLiked ? filledIcon("heart") : icon("heart"), one.likes > 0 && el("span", null, String(one.likes)));
  };
  let isAsking = false;
  // At once here, and put back if AniList says no.
  one.like = async () => {
    if (isAsking) return;
    isAsking = true;
    const before = { likes: one.likes, isLiked: one.isLiked };
    Object.assign(one, { likes: Math.max(0, one.likes + (one.isLiked ? -1 : 1)), isLiked: !one.isLiked });
    show();
    const isDone = await attempt(async () => Object.assign(one, await api(`activity/${one.id}/like`, null)));
    if (!isDone) Object.assign(one, before);
    show();
    isAsking = false;
  };
  button.addEventListener("click", one.like);
  show();
  return button;
}

/** `hasName` when they're of several people: each says whose it is. */
function activityLine(one, hasName) {
  const { media, user } = one;
  const to = media ? address(media) : hasName ? pageOf(user.name) : null;
  const image = media ? picture(media.cover) : hasName ? picture(user.avatar, { class: "round" }) : el("span.round.sign", null, icon("message"));
  const post = !media && el("p.post", null, one.text);
  if (post && one.text.length > LONG) post.classList.add("cut");
  const more = post && one.text.length > LONG && word(null, "Read more", () => {
    more.textContent = post.classList.toggle("cut") ? "Read more" : "Show less";
  });
  const facts = el(
    "p.about-it",
    null,
    hasName && [media && picture(user.avatar, { class: "tiny" }), el("a", { href: pageOf(user.name) }, user.name)],
    el("span", null, ago(one.at)),
    one.replies > 0 && el("a", { href: one.address, target: "_blank", rel: "noopener" }, one.replies === 1 ? "1 reply" : `${one.replies} replies`),
  );
  const line = el(
    "div.activity",
    null,
    to ? el("a", { href: to, tabindex: "-1", "aria-hidden": "true" }, image) : image,
    el("div", null, media ? el("p", null, one.what + " ", el("a", { href: to }, media.title)) : [post, more], facts),
    heart(one),
  );
  onHold(line, (anchor) =>
    menu(anchor, [
      { icon: "heart", label: one.isLiked ? "Unlike" : "Like", act: one.like },
      media && { icon: "info", label: isManga(media) ? "Manga page" : "Anime page", act: () => (location.hash = to) },
      hasName && { icon: "user", label: `${user.name}'s profile`, act: () => (location.hash = pageOf(user.name)) },
      { icon: "open", label: "View on AniList", act: () => outside(one.address) },
    ]),
  );
  return line;
}

/** What someone was up to, or without `user` those who are followed. */
function feed(user) {
  const hasName = user == null;
  const list = el("div");
  const end = el("div.end", null, loading());
  const seen = {};
  let page = 0;
  const more = async () => {
    fill(end, loading());
    try {
      const found = await api("activity" + query({ user, page: page + 1 }));
      page += 1;
      // Something new since the page before moves them on.
      found.items.filter((one) => !seen[one.id]).forEach((one) => {
        seen[one.id] = true;
        list.append(activityLine(one, hasName));
      });
      if (!list.children.length && !found.hasMore) {
        const text = hasName ? "Follow people on AniList." : "";
        fill(end, empty("users", "Nothing here yet", text));
      } else fill(end, found.hasMore && word(null, "Show more", more));
    } catch (e) {
      const again = word("refresh", "Try again", more);
      fill(end, list.children.length ? again : empty("info", "Couldn't load the activity", e.message, again));
    }
  };
  more();
  return el("div.feed", null, list, end);
}

// --- next to it ------------------------------------------------------------------------

function side(profile) {
  const line = (media, facts, share) => {
    const row = el(
      "a",
      { href: address(media) },
      picture(media.cover),
      el(
        "span",
        null,
        el("strong", null, media.title),
        el("small", null, facts),
        share != null && el("span.progress", null, el("u", { style: { width: share * 100 + "%" } })),
      ),
    );
    onHold(row, mediaMenu(media));
    return row;
  };
  const watching = (media) => {
    const { progress } = media.entry;
    if (!media.count) return line(media, `Episode ${progress}`);
    return line(media, `Episode ${progress} of ${media.count}`, Math.min(1, progress / media.count));
  };
  const completed = (media) => {
    const { score } = media.entry;
    const facts = [
      media.finished && `Finished ${media.finished}`,
      media.count > 0 && plural(media.count, "episode"),
      score > 0 && `Scored ${score / 10}`,
    ];
    return line(media, facts.filter(Boolean).join(" · ") || "Completed");
  };
  const most = Math.max(1, ...profile.genres.map(([, count]) => count));
  const genre = ([name, count]) =>
    el(
      "a",
      { href: "#/search?genre=" + encodeURIComponent(name) },
      el("span", null, name),
      el("i", null, el("u", { style: { width: (count / most) * 100 + "%" } })),
      el("em", null, many(count)),
    );
  return el(
    "aside",
    null,
    profile.isOwn && profile.watching.length > 0 && el("section", null, el("h2", null, "Watching now"), profile.watching.map(watching)),
    profile.isOwn &&
      profile.completed.length > 0 &&
      el(
        "section",
        null,
        el("h2", null, "Completed", el("small", null, many(profile.completedCount)), el("a.word", { href: "#/lists?list=COMPLETED" }, "See all")),
        profile.completed.map(completed),
      ),
    profile.genres.length > 0 && el("section.genre-bars", null, el("h2", null, "Top genres"), profile.genres.map(genre)),
  );
}

// --- the other tabs ------------------------------------------------------------------------

const outward = (address) => ({ href: address, target: "_blank", rel: "noopener" });

/** Someone's picture over their name. */
const tile = (props, name, image) => el("a", props, el("span.square", null, picture(image)), el("span", null, name));

function favorites({ isOwn, favorites: { anime, manga, characters } }) {
  if (!anime.length && !manga.length && !characters.length) {
    return empty("heart", "No favorites yet", isOwn ? "Add them on AniList." : "");
  }
  const part = (name, content) => el("section", null, el("h2", null, name), content);
  return [
    anime.length > 0 && part("Anime", posters(anime)),
    manga.length > 0 && part("Manga", posters(manga)),
    characters.length > 0 && part("Characters", el("div.people.round", null, characters.map((c) => tile(outward(c.address), c.name, c.image)))),
  ];
}

function people(profile, isFollowing, again) {
  const all = isFollowing ? profile.following : profile.followers;
  if (!all) {
    const own = isFollowing ? "who you follow" : "your followers";
    const others = isFollowing ? `who ${profile.name} follows` : `${profile.name}'s followers`;
    return empty("info", `Couldn't load ${profile.isOwn ? own : others}`, "AniList didn't answer just now.", word("refresh", "Try again", again));
  }
  if (!all.first.length) return empty("users", isFollowing ? "Not following anyone yet" : "No followers yet", "");
  const rest = all.hasMore ? 0 : all.count - all.first.length;
  const list = isFollowing ? "following" : "followers";
  return [
    grid("people", all.first, (user) => tile({ href: pageOf(user.name) }, user.name, user.avatar)),
    (rest > 0 || all.hasMore) &&
      el("p.the-rest", null, rest > 0 ? `And ${many(rest)} more ` : "And more ", el("a", outward(`${profile.address}/${list}`), "on AniList"), "."),
  ];
}

// --- the page ----------------------------------------------------------------------------------

export async function profile(root, [name], asked) {
  if (!state.app.viewer) {
    const login = filled("login", "Log in", () => dispatchEvent(new Event("login")));
        fill(root, el("div.content", null, el("h1", null, "Profile"), empty("users", "Log in with AniList", "", login)));
    // Once logged in it's another page.
    return { update: async () => state.app.viewer && dispatchEvent(new Event("hashchange")) };
  }
  let tab = asked.get("tab") || "activity";
  let showsOwn = false;
  /** They keep what they've loaded while another tab is shown. */
  let feeds = {};
  let all = await api("profile" + query({ name }));

  const load = async () => {
    all = await api("profile" + query({ name, again: true }));
    feeds = {};
    show();
  };
  const again = () => attempt(load);
  const choose = (chosen) => {
    tab = chosen;
    history.replaceState(null, "", `#/profile${name ? "/" + encodeURIComponent(name) : ""}?tab=${tab}`);
    dispatchEvent(new Event("moved"));
    show();
  };
  const follow = async (e) => {
    const button = e.currentTarget;
    button.disabled = true;
    await attempt(async () => {
      all.isFollowed = await api(`people/${all.id}/follow`, null);
      toast(all.isFollowed ? `Following ${all.name}` : `Stopped following ${all.name}`);
    });
    show();
  };

  const count = (people) => people && many(people.count) + (people.hasMore ? "+" : "");
  const totals = () => {
    const days = all.minutes / 1440;
    const numbers = [
      all.following && [count(all.following), "following", "following"],
      all.followers && [count(all.followers), all.followers.count === 1 ? "follower" : "followers", "followers"],
      [many(all.anime), "anime"],
      [many(all.episodes), "episodes"],
      [days >= 10 ? many(days) : days.toFixed(1), "days watched"],
      [all.score ? Math.round(all.score) + "%" : "–", "mean score"],
      all.chapters > 0 && [many(all.chapters), "chapters read"],
    ].filter(Boolean);
    return el(
      "p.totals",
      null,
      numbers.map(([number, what, to]) =>
        el("span", null, el("b", null, number), " ", to ? el("button", { onclick: () => choose(to) }, what) : what),
      ),
    );
  };
  const activity = () => {
    const id = all.isOwn && !showsOwn ? null : all.id;
    const key = id == null ? "followed" : "own";
    feeds[key] = feeds[key] || feed(id);
    const whose = all.isOwn && choices([[false, "People you follow"], [true, "You"]], showsOwn, (chosen) => {
      showsOwn = chosen;
      show();
    });
    return el("div.profile", null, el("div", null, whose, feeds[key]), side(all));
  };

  const show = () => {
    const since = new Date(all.since * 1000).toLocaleDateString("en-US", { month: "long", year: "numeric" });
    const facts = [all.since > 0 && `On AniList since ${since}`, !all.isOwn && all.isFollower && "Follows you"];
    // A phone has no room for them, and they're above.
    const inTab = (people) => (matchMedia("(max-width: 639px)").matches ? null : count(people));
    const names = [
      ["activity", "Activity"],
      ["favorites", "Favorites"],
      ["following", "Following", inTab(all.following)],
      ["followers", "Followers", inTab(all.followers)],
    ];
    const head = el(
      "div.who",
      null,
      picture(all.avatar),
      el("div", null, el("h1", null, all.name), el("p", null, facts.filter(Boolean).join(" · "))),
      el(
        "span.buttons",
        null,
        !all.isOwn &&
          (all.isFollowed ? word("userCheck", "Following", follow, { class: "quiet" }) : filled("userPlus", "Follow", follow)),
        iconButton("refresh", "Refresh", again),
        iconButton("open", "Open on AniList", () => outside(all.address)),
      ),
    );
    const parts = {
      activity,
      favorites: () => favorites(all),
      following: () => people(all, true, again),
      followers: () => people(all, false, again),
    };
    const panel = el("div.panel", null, (parts[tab] || activity)());
    overArt(root, all.banner, [head, totals()], tabs(names, tab, choose), panel);
    root.firstChild.classList.add("short");
    root.children[1].classList.toggle("bare", !all.banner);
  };
  show();
  return { title: all.name };
}
