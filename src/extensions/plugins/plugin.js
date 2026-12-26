// What plugins find besides what every extension does: `$ui` with its context,
// `$app`, and what was allowed of `$anilist` and `$database`. `host` is
// Sabiko's side of it.
//
// Returns what Sabiko calls: to start, on an event of the window, and when
// something happened in the app.
(function (host) {
    "use strict"
    const g = globalThis

    const messageOf = e => (typeof e?.message === "string" ? e.message : String(e))

    /** The function, whose errors only end up in the log. */
    const safe = (fn, label) => (...args) => {
        try {
            const result = fn(...args)
            if (typeof result?.then === "function") result.then(null, e => console.error(`${label}: ${messageOf(e)}`))
            return result
        } catch (e) {
            console.error(`${label}: ${messageOf(e)}`)
        }
    }

    const later = (fn, label) => g.setTimeout(safe(fn, label), 0)

    let lastId = 0
    const newId = kind => kind + ++lastId

    /** Functions waiting for something, and how to stop one from it. */
    function listeners(label) {
        const all = new Set()
        return {
            add(fn) {
                all.add(fn)
                return () => void all.delete(fn)
            },
            call: (...args) => [...all].forEach(fn => safe(fn, label)(...args)),
        }
    }

    // --- what the plugin shows ------------------------------------------------------

    const trays = []
    const actions = []
    const webviews = []
    const modals = []
    let isDrawing = false

    function draw() {
        isDrawing = false
        host.emit(
            "state",
            JSON.stringify({
                trays: trays.map(tray => ({
                    id: tray.id,
                    icon: tray.options.iconUrl,
                    tooltip: tray.options.tooltipText,
                    hasContent: tray.options.withContent !== false,
                    width: tray.options.width,
                    minHeight: tray.options.minHeight,
                    badge: tray.number,
                    tree: treeOf(tray),
                })),
                actions: actions.filter(action => action.isMounted).map(({ id, kind, props }) => ({ id, kind, ...props })),
                modals: modals.filter(modal => modal.isOpen).map(modalOf),
                webviews: webviews.map(({ id, options, hidden, content }) => ({ id, ...options, hidden, html: htmlOf(content) })),
            }),
        )
    }

    function treeOf(tray) {
        if (!tray.content) return null
        try {
            return tray.content()
        } catch (e) {
            console.error(`tray.render: ${messageOf(e)}`)
            return { type: "alert", props: { title: "The plugin failed", description: messageOf(e), intent: "alert" } }
        }
    }

    const modalOf = modal => {
        const { title, description } = modal.options
        const props = { title, description, open: true, items: [treeOf(modal)], onOpenChange: modal.id }
        // Each time it opens it's another one.
        return { id: `${modal.id}-${modal.times}`, tree: { type: "modal", props } }
    }

    function htmlOf(content) {
        try {
            return content ? String(content()) : ""
        } catch (e) {
            console.error(`webview.setContent: ${messageOf(e)}`)
            return ""
        }
    }

    function drawSoon() {
        if (!isDrawing) {
            isDrawing = true
            g.setTimeout(draw, 0)
        }
    }

    // --- state ------------------------------------------------------------------------

    const effects = new Set()

    class State {
        #value
        constructor(value) {
            this.#value = value
        }
        get value() {
            return this.#value
        }
        set value(next) {
            this.set(next)
        }
        // Also used without the state they're of.
        get = () => this.#value
        set = next => {
            const value = typeof next === "function" ? next(this.#value) : next
            const isSame = value === this.#value && (value === null || typeof value !== "object")
            if (isSame) return
            this.#value = value
            for (const { fn, deps } of effects) if (deps.includes(this)) later(fn, "effect")
            drawSoon()
        }
    }

    function effect(fn, deps = []) {
        const entry = { fn, deps }
        effects.add(entry)
        return () => void effects.delete(entry)
    }

    function computed(fn, deps) {
        const state = new State(fn())
        effect(() => state.set(fn()), deps)
        return state
    }

    const fields = new Map()
    const handlers = new Map()

    /** What's typed or chosen in a field. */
    class FieldRef {
        id = newId("field")
        changed = listeners("onValueChange")
        constructor(value) {
            this.current = value
            fields.set(this.id, this)
        }
        setValue(value) {
            this.current = value
            drawSoon()
        }
        onValueChange(fn) {
            return this.changed.add(fn)
        }
    }

    // --- components ----------------------------------------------------------------------

    /** What each takes without having to name it. */
    const components = {
        div: "items",
        flex: "items",
        stack: "items",
        p: "items",
        a: "items",
        tabs: "items",
        tabsList: "items",
        tabsContent: "items",
        text: "text",
        span: "text",
        badge: "text",
        anchor: "text",
        css: "css",
        button: "label",
        input: "label",
        select: "label",
        checkbox: "label",
        radioGroup: "label",
        switch: "label",
        dropdownMenuLabel: "label",
        tooltip: "item",
        dropdownMenuItem: "item",
        tabsTrigger: "item",
        img: "src",
        modal: null,
        dropdownMenu: null,
        popover: null,
        alert: null,
        dropdownMenuSeparator: null,
    }

    const component = (type, main) => (first, rest) => {
        const isMain = ["string", "number"].includes(typeof first) || Array.isArray(first) || (main === "item" && !!first?.type)
        const props = main && isMain ? { ...rest, [main]: first } : { ...(typeof first === "object" ? first : null) }
        if (props.fieldRef instanceof FieldRef) {
            props.value ??= props.fieldRef.current
            props.fieldRef = props.fieldRef.id
        }
        for (const [name, value] of Object.entries(props)) if (value instanceof State) props[name] = value.get()
        return { type, props }
    }

    const makers = Object.fromEntries(Object.entries(components).map(([type, main]) => [type, component(type, main)]))

    // --- trays, actions and web pages ---------------------------------------------------------

    function newTray(options) {
        const [opened, closed, clicked] = [listeners("tray.onOpen"), listeners("tray.onClose"), listeners("tray.onClick")]
        const tray = {
            ...makers,
            id: newId("tray"),
            options: options ?? {},
            content: null,
            number: null,
            opened,
            closed,
            clicked,
            render(fn) {
                tray.content = fn
                drawSoon()
            },
            htm: fn => tray.render(() => ({ type: "html", props: { html: String(fn()) } })),
            update: drawSoon,
            open: () => host.emit("tray-open", JSON.stringify(tray.id)),
            close: () => host.emit("tray-close", JSON.stringify(tray.id)),
            onOpen: opened.add,
            onClose: closed.add,
            onClick: clicked.add,
            updateBadge(badge) {
                tray.number = badge && typeof badge === "object" ? badge : { number: badge }
                drawSoon()
            },
        }
        trays.push(tray)
        drawSoon()
        return tray
    }

    function newModal(options) {
        const set = isOpen => () => {
            if (isOpen && !modal.isOpen) modal.times++
            modal.isOpen = isOpen
            drawSoon()
        }
        const modal = {
            ...makers,
            id: newId("modal"),
            options: options ?? {},
            content: null,
            isOpen: false,
            times: 0,
            render(fn) {
                modal.content = fn
                drawSoon()
            },
            update: drawSoon,
            open: set(true),
            close: set(false),
        }
        handlers.set(modal.id, ({ open }) => open || modal.close())
        modals.push(modal)
        return modal
    }

    const newAction = kind => props => {
        const clicked = listeners("action.onClick")
        const change = values => {
            Object.assign(action, values)
            drawSoon()
        }
        const setter = name => value => change({ props: { ...action.props, [name]: value } })
        const action = {
            id: newId("action"),
            kind,
            props: { label: "", ...props },
            isMounted: false,
            clicked,
            mount: () => change({ isMounted: true }),
            unmount: () => change({ isMounted: false }),
            setLabel: setter("label"),
            setLoading: setter("loading"),
            setDisabled: setter("disabled"),
            setStyle: setter("style"),
            setIntent: setter("intent"),
            setTooltipText: setter("tooltipText"),
            setFor: setter("for"),
            onClick: clicked.add,
        }
        actions.push(action)
        return action
    }

    function newWebview(options) {
        const channels = new Map()
        const channel = name => {
            if (!channels.has(name)) channels.set(name, listeners("webview.channel"))
            return channels.get(name)
        }
        const [mounted, loaded, unmounted] = ["onMount", "onLoad", "onUnmount"].map(name => listeners(`webview.${name}`))
        const send = (name, payload) => host.emit("webview-message", JSON.stringify({ id: webview.id, name, payload }))
        const show = isShown => () => {
            webview.hidden = !isShown
            drawSoon()
        }
        const webview = {
            ...makers,
            id: newId("webview"),
            options: { ...options },
            hidden: !!options?.hidden,
            content: null,
            mounted,
            loaded,
            unmounted,
            received: (name, payload) => channel(name).call(payload),
            setContent(content) {
                webview.content = typeof content === "function" ? content : () => content
                drawSoon()
            },
            update: drawSoon,
            setOptions(changes) {
                Object.assign(webview.options, changes)
                drawSoon()
            },
            show: show(true),
            hide: show(false),
            close: show(false),
            isHidden: () => webview.hidden,
            getScreenPath: () => screenState.pathname,
            onMount: mounted.add,
            onLoad: loaded.add,
            onUnmount: unmounted.add,
            channel: {
                on: (name, fn) => channel(name).add(fn),
                send,
                /** Keeps the page's value the same as a state's. */
                sync(name, value) {
                    const push = () => send(name, value instanceof State ? value.get() : value)
                    if (value instanceof State) effect(push, [value])
                    loaded.add(push)
                    push()
                },
            },
        }
        webviews.push(webview)
        drawSoon()
        return webview
    }

    // --- the parts of the context ----------------------------------------------------------------

    /** Has any function there is, which does nothing: for what Sabiko lacks. */
    const nothing = () =>
        new Proxy({}, { get: (_, name) => (name === "then" ? undefined : () => Promise.resolve(undefined)) })

    /** What there is, and nothing for what Seanime has besides. */
    const partly = object => {
        const rest = nothing()
        return new Proxy(object, { get: (_, name) => (name in object ? object[name] : rest[name]) })
    }

    /** Changes to Seanime's own pages, which aren't here, do nothing. */
    function fakeElement() {
        const known = { id: newId("element"), tagName: "DIV", attributes: {} }
        const empty = { getChildren: [], query: [], getAttributes: {}, getDataAttributes: {} }
        const get = (_, name) => {
            if (name in known) return known[name]
            if (typeof name !== "string" || name === "then") return undefined
            if (name in empty) return () => Promise.resolve(empty[name])
            if (/^has[A-Z]/.test(name)) return () => Promise.resolve(false)
            return /^(get[A-Z]|query)/.test(name) ? () => Promise.resolve(null) : () => {}
        }
        return new Proxy(known, { get })
    }
    const stops = () => [() => {}, () => {}]
    const dom = {
        query: () => Promise.resolve([]),
        queryOne: () => Promise.resolve(null),
        observe: stops,
        observeInView: stops,
        createElement: () => Promise.resolve(fakeElement()),
        asElement: fakeElement,
        onReady: fn => void later(fn, "dom.onReady"),
        onMainTabReady: fn => void later(fn, "dom.onMainTabReady"),
        viewport: { getSize: () => Promise.resolve({ width: 1920, height: 1080 }), onResize: () => () => {} },
        clipboard: { write: text => host.emit("clipboard", JSON.stringify(String(text))) },
    }

    const cached = new Map()
    const cache = {
        get(key) {
            const entry = cached.get(key)
            if (entry && entry.until < Date.now()) cached.delete(key)
            return cached.get(key)?.value
        },
        set(key, value, options) {
            const ttl = typeof options === "number" ? options : options?.ttl
            cached.set(key, { value, until: ttl ? Date.now() + ttl : Infinity })
        },
        has: key => cache.get(key) !== undefined,
        remove: key => void cached.delete(key),
        delete: key => void cached.delete(key),
        clear: () => cached.clear(),
        size: () => cached.size,
        getOrSet(key, load, options) {
            if (cache.has(key)) return cache.get(key)
            const keep = value => {
                cache.set(key, value, options)
                return value
            }
            const value = load()
            return typeof value?.then === "function" ? value.then(keep) : keep(value)
        },
    }
    cache.remember = cache.getOrLoad = cache.getOrSet

    const at = (object, path) => (path ? String(path).split(".").reduce((o, key) => o?.[key], object) : object)
    function setAt(object, path, value) {
        const keys = String(path).split(".")
        const last = keys.pop()
        const parent = keys.reduce((o, key) => {
            if (o[key] === null || typeof o[key] !== "object") o[key] = {}
            return o[key]
        }, object)
        parent[last] = value
    }

    const settings = {
        define(name, defaults) {
            const key = `settings:${name}`
            const changed = listeners("settings.watch")
            let values = { ...defaults, ...g.$storage?.get(key) }
            const defined = {
                get: path => at(values, path),
                set(path, value) {
                    if (typeof path === "object") Object.assign(values, path)
                    else setAt(values, path, value)
                    changed.call(values)
                },
                save: () => g.$storage?.set(key, values),
                reset() {
                    values = { ...defaults }
                    defined.save()
                },
                watch: changed.add,
                fieldRef(path) {
                    const ref = new FieldRef(at(values, path))
                    ref.onValueChange(value => setAt(values, path, value))
                    return ref
                },
            }
            return defined
        },
    }

    const every = (fn, ms, label) => {
        const id = g.setInterval(safe(fn, label), Math.floor(ms || 0))
        return () => g.clearInterval(id)
    }
    const jobs = {
        debounce(fn, ms) {
            let id
            return (...args) => {
                g.clearTimeout(id)
                id = g.setTimeout(safe(fn, "debounce"), ms || 300, ...args)
            }
        },
        singleflight: (_, fn) => fn(),
        poll: (fn, ms) => every(fn, ms || 1000, "poll"),
        cancel() {},
        cancelAll() {},
        isRunning: () => false,
    }

    let screenState = { pathname: "/", searchParams: {} }
    const navigated = listeners("screen.onNavigate")
    const screen = {
        navigateTo: (path, searchParams) => host.emit("navigate", JSON.stringify({ path, searchParams: searchParams ?? {} })),
        reload: () => host.emit("reload", "null"),
        loadCurrent: () => later(() => navigated.call(screenState), "screen.onNavigate"),
        onNavigate: navigated.add,
        state: () => screenState,
    }

    // --- the context ---------------------------------------------------------------------------------

    /** What the app knows, or an error of it, as a promise. */
    const ask = async (question, ...args) => JSON.parse(host[question](...args))
    const none = value => () => Promise.resolve(value)

    const toast = level => message => host.toast(level, String(message))
    const context = {
        state: value => new State(value),
        computed,
        effect,
        fieldRef: value => new FieldRef(value),
        setTimeout(fn, ms) {
            const id = g.setTimeout(safe(fn, "setTimeout"), Math.floor(ms || 0))
            return () => g.clearTimeout(id)
        },
        setInterval: (fn, ms) => every(fn, ms, "setInterval"),
        registerEventHandler(name, fn) {
            handlers.set(name, fn)
            return () => void handlers.delete(name)
        },
        eventHandler(key, fn) {
            handlers.set(`eventHandler:${key}`, fn)
            return `eventHandler:${key}`
        },
        fetch: g.fetch,
        toast: {
            success: toast("success"),
            info: toast("info"),
            warning: toast("warning"),
            alert: toast("warning"),
            error: toast("error"),
        },
        newTray,
        newWebview,
        newModal,
        newCommandPalette: () => ({
            ...makers,
            setItems() {},
            refresh() {},
            open() {},
            close() {},
            setInput() {},
            getInput: () => "",
            onOpen() {},
            onClose() {},
        }),
        newForm: () => ({ ...makers }),
        action: {
            newAnimePageButton: newAction("anime-page-button"),
            newMangaPageButton: newAction("manga-page-button"),
            newAnimePageDropdownItem: newAction("anime-page-dropdown"),
            newMangaPageDropdownItem: newAction("manga-page-dropdown"),
            newAnimeLibraryDropdownItem: newAction("anime-library-dropdown"),
            newMangaLibraryDropdownItem: newAction("manga-library-dropdown"),
            newMediaCardContextMenuItem: newAction("media-card-context"),
            newEpisodeCardContextMenuItem: newAction("episode-card-context"),
            newEpisodeGridItemMenuItem: newAction("episode-grid-menu"),
        },
        screen,
        dom,
        cache,
        settings,
        jobs,
        anime: partly({
            getAnimeEntry: id => ask("animeEntry", id),
            getAnimeMetadata: none(null),
            getEpisodeCollection: none(null),
            getEntryDownloadInfo: none(null),
            registerEntryEpisodeTab: () => ({ unregister() {} }),
        }),
        manga: partly({
            getCollection: () => ask("collection", "MANGA", false),
            getMangaEntry: async id => ({ mediaId: id, media: await ask("media", id, false) }),
            getChapterContainer: none(null),
            getDownloadedChapters: none([]),
            getProviders: none([]),
        }),
        notification: { send: toast("info") },
        externalPlayerLink: { open: url => host.emit("open-url", JSON.stringify(String(url))) },
    }
    const missing =
        "continuity fillerManager autoDownloader autoScanner autoSelect torrentSearch scanner onlinestream mediastream " +
        "playback videoCore torrentstream torrentClient downloader extensions appSettings mpv discord cron chromeDP"
    for (const name of missing.split(" ")) context[name] = nothing()

    // --- globals -----------------------------------------------------------------------------------------

    const interfaces = []
    g.$ui = { register: fn => void interfaces.push(fn) }

    const shared = new Map()
    g.$shared = { define: (name, make) => void shared.set(name, make), use: name => shared.get(name)?.() }

    const hooks = new Map()
    // Plugins expect the version of Seanime's API that they're made for.
    const app = {
        getVersion: "3.10.3",
        getVersionName: "Sabiko",
        invalidateClientQuery() {},
        getClientIds: () => [],
        getClientPlatform: () => "denshi",
    }
    g.$app = new Proxy(app, {
        get(_, name) {
            if (name in app) return app[name]
            if (typeof name !== "string" || !name.startsWith("on")) return undefined
            if (!hooks.has(name)) hooks.set(name, listeners(name))
            return hooks.get(name).add
        },
    })

    if (host.anilist) {
        const { anilist } = host
        const get = (question, ...args) => JSON.parse(host[question](...args))
        const list = kind => isFresh => get("collection", kind, !!isFresh)
        const update = (id, status, score, progress) => anilist.update(id, status ?? undefined, score ?? undefined, progress ?? undefined)
        g.$anilist = {
            getAnime: id => get("media", id, false),
            getAnimeDetails: id => get("media", id, true),
            getManga: id => get("media", id, false),
            getMangaDetails: id => get("media", id, true),
            getAnimeCollection: list("ANIME"),
            getRawAnimeCollection: list("ANIME"),
            getMangaCollection: list("MANGA"),
            getRawMangaCollection: list("MANGA"),
            getAnimeCollectionWithRelations: () => list("ANIME")(false),
            refreshAnimeCollection: () => list("ANIME")(true),
            refreshMangaCollection: () => list("MANGA")(true),
            updateEntry: update,
            updateEntryProgress: (id, progress) => update(id, null, null, progress),
            updateEntryRepeat() {},
            deleteEntry: id => anilist.remove(id),
            addMediaToCollection: ids => (ids ?? []).forEach(id => update(id, "PLANNING")),
            customQuery: (body, token) => JSON.parse(anilist.query(JSON.stringify(body), token || "")),
            listAnime: (page, search, perPage) => JSON.parse(anilist.search(page || 1, search || "", perPage || 20)),
            clearCache() {},
            getRequestProvider: () => "anilist",
        }
    }

    if (host.database) {
        const { database } = host
        const files = () => JSON.parse(database.files())
        g.$database = {
            anilist: {
                getToken: () => database.token(),
                getUsername: () => database.userName(),
                getAvatarUrl: () => database.avatar(),
            },
            localFiles: { getAll: files, findBy: fn => files().filter(fn), save() {}, insert() {} },
            autoDownloaderRules: nothing(),
            autoDownloaderProfiles: nothing(),
            autoDownloaderItems: nothing(),
            silencedMediaEntries: { getAllIds: () => [], isSilenced: () => false, setSilenced() {} },
            mediaFillers: nothing(),
        }
    }

    // --- what Sabiko calls -----------------------------------------------------------------------------------

    const byId = (all, id) => all.find(one => one.id === id)
    const on = {
        handler: ({ name, payload }) => safe(handlers.get(name) ?? (() => {}), name)(payload ?? {}),
        field({ field, value, handler }) {
            const ref = fields.get(field)
            if (ref) {
                ref.current = value
                ref.changed.call(value)
            }
            if (handler) on.handler({ name: handler, payload: { value } })
        },
        trayOpened: ({ id }) => byId(trays, id)?.opened.call(),
        trayClosed: ({ id }) => byId(trays, id)?.closed.call(),
        trayClicked: ({ id }) => byId(trays, id)?.clicked.call(),
        action: ({ id, media }) => byId(actions, id)?.clicked.call({ media }),
        pageLoaded({ id }) {
            byId(webviews, id)?.mounted.call()
            byId(webviews, id)?.loaded.call()
        },
        pageClosed: ({ id }) => byId(webviews, id)?.unmounted.call(),
        pageSent: ({ id, name, payload }) => byId(webviews, id)?.received(name, payload),
        navigated({ pathname, searchParams }) {
            screenState = { pathname, searchParams }
            navigated.call(screenState)
        },
    }

    return {
        start() {
            // Declared by the plugin's code, which ran before this.
            g.init?.()
            for (const fn of interfaces) fn(context)
            draw()
        },
        event(json) {
            const { kind, ...event } = JSON.parse(json)
            on[kind](event)
        },
        hook(name, json) {
            if (hooks.has(name)) hooks.get(name).call({ ...JSON.parse(json), next() {}, preventDefault() {} })
        },
    }
})
