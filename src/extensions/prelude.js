// What extensions find when they start: the parts of browsers, Node and
// Seanime's extension API that they use. `host` is Sabiko's side of it.
//
// Returns what Sabiko calls: how a request ended, a timer that's due, and a
// method of the extension's provider that's wanted.
(function (host) {
    "use strict"
    const g = globalThis

    // --- bytes -----------------------------------------------------------------

    const isNone = v => v === undefined || v === null

    /** The bytes of a text, a buffer or a list of numbers. */
    function toBytes(v) {
        if (isNone(v)) return new Uint8Array(0)
        if (typeof v === "string") return host.utf8(v)
        if (v instanceof ArrayBuffer) return new Uint8Array(v)
        if (ArrayBuffer.isView(v)) return new Uint8Array(v.buffer, v.byteOffset, v.byteLength)
        if (Array.isArray(v)) return Uint8Array.from(v)
        if (typeof v === "object") return host.utf8(JSON.stringify(v) ?? "")
        return host.utf8(String(v))
    }

    const isBytes = v => v instanceof ArrayBuffer || ArrayBuffer.isView(v)

    const latin1 = {
        parse: s => Uint8Array.from(s, c => c.codePointAt(0)),
        stringify(bytes) {
            let s = ""
            for (const b of bytes) s += String.fromCharCode(b)
            return s
        },
    }
    const hex = {
        parse(s) {
            if (s.length % 2 || /[^0-9a-f]/i.test(s)) return null
            return Uint8Array.from(s.match(/../g) ?? [], pair => parseInt(pair, 16))
        },
        stringify(bytes) {
            let s = ""
            for (const b of bytes) s += b.toString(16).padStart(2, "0")
            return s
        },
    }
    const utf16 = isLittle => ({
        parse(s) {
            const view = new DataView(new ArrayBuffer(s.length * 2))
            for (let i = 0; i < s.length; i++) view.setUint16(i * 2, s.charCodeAt(i), isLittle)
            return new Uint8Array(view.buffer)
        },
        stringify(bytes) {
            const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength)
            let s = ""
            for (let i = 0; i + 1 < bytes.length; i += 2) s += String.fromCharCode(view.getUint16(i, isLittle))
            return s
        },
    })
    const encodings = {
        Utf8: { parse: host.utf8, stringify: host.text },
        Base64: { parse: s => host.fromBase64(s) ?? null, stringify: host.base64 },
        Hex: hex,
        Latin1: latin1,
        Utf16: utf16(false),
        Utf16LE: utf16(true),
    }

    g.atob = s => {
        const bytes = host.fromBase64(String(s).trim())
        if (!bytes) throw new Error("invalid base64")
        return latin1.stringify(bytes)
    }
    g.btoa = s => host.base64(latin1.parse(String(s)))

    g.TextEncoder = class TextEncoder {
        encode(s = "") {
            return host.utf8(String(s))
        }
    }
    g.TextDecoder = class TextDecoder {
        decode(v) {
            return host.text(toBytes(v))
        }
    }

    const nodeEncodings = {
        utf8: encodings.Utf8,
        "utf-8": encodings.Utf8,
        base64: encodings.Base64,
        base64url: {
            parse: encodings.Base64.parse,
            stringify: bytes => host.base64(bytes).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, ""),
        },
        hex,
        latin1,
        binary: latin1,
        ascii: latin1,
        utf16le: encodings.Utf16LE,
        ucs2: encodings.Utf16LE,
    }
    const nodeEncoding = name => {
        const encoding = nodeEncodings[String(name ?? "utf8").toLowerCase()]
        if (!encoding) throw new TypeError(`Unknown encoding: ${name}`)
        return encoding
    }

    class Buffer extends Uint8Array {
        static from(v, encoding) {
            const bytes = typeof v === "string" ? (nodeEncoding(encoding).parse(v) ?? []) : toBytes(v)
            const buffer = new Buffer(bytes.length)
            buffer.set(bytes)
            return buffer
        }
        static alloc(size, fill = 0) {
            return new Buffer(size).fill(fill)
        }
        static isBuffer(v) {
            return v instanceof Buffer
        }
        static byteLength(v, encoding) {
            return Buffer.from(v, encoding).length
        }
        static concat(list) {
            const whole = new Buffer(list.reduce((size, part) => size + part.length, 0))
            let at = 0
            for (const part of list) {
                whole.set(part, at)
                at += part.length
            }
            return whole
        }
        toString(encoding, start = 0, end = this.length) {
            return nodeEncoding(encoding).stringify(this.subarray(start, end))
        }
        equals(other) {
            return this.length === other.length && this.every((b, i) => b === other[i])
        }
    }
    g.Buffer = Buffer

    // --- addresses ---------------------------------------------------------------

    class URLSearchParams {
        #pairs = []
        #changed

        constructor(from = "", changed = () => {}) {
            this.#changed = changed
            if (typeof from === "string") this.#pairs = host.parseQuery(from.replace(/^\?/, ""))
            else if (typeof from[Symbol.iterator] === "function") this.#pairs = [...from].map(([k, v]) => [String(k), String(v)])
            else this.#pairs = Object.entries(from).map(([k, v]) => [k, String(v)])
        }
        get size() {
            return this.#pairs.length
        }
        append(name, value) {
            this.#pairs.push([String(name), String(value)])
            this.#changed()
        }
        set(name, value) {
            const at = this.#pairs.findIndex(([k]) => k === String(name))
            this.#pairs = this.#pairs.filter(([k], i) => k !== String(name) || i === at)
            if (at >= 0) this.#pairs[at][1] = String(value)
            else this.#pairs.push([String(name), String(value)])
            this.#changed()
        }
        delete(name) {
            this.#pairs = this.#pairs.filter(([k]) => k !== String(name))
            this.#changed()
        }
        get(name) {
            return this.#pairs.find(([k]) => k === String(name))?.[1] ?? null
        }
        getAll(name) {
            return this.#pairs.filter(([k]) => k === String(name)).map(([, v]) => v)
        }
        has(name) {
            return this.get(name) !== null
        }
        sort() {
            this.#pairs.sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
            this.#changed()
        }
        forEach(fn) {
            for (const [k, v] of this.#pairs) fn(v, k, this)
        }
        entries() {
            return this.#pairs.map(pair => [...pair])[Symbol.iterator]()
        }
        keys() {
            return this.#pairs.map(([k]) => k)[Symbol.iterator]()
        }
        values() {
            return this.#pairs.map(([, v]) => v)[Symbol.iterator]()
        }
        [Symbol.iterator]() {
            return this.entries()
        }
        toString() {
            return host.formatQuery(this.#pairs)
        }
    }

    class URL {
        #parts
        #params

        constructor(address, base) {
            this.#read(host.parseUrl(String(address), isNone(base) ? undefined : String(base)), address)
        }
        #read(parts, address) {
            if (!parts) throw new TypeError(`Invalid URL: ${address}`)
            this.#parts = parts
            this.#params = new URLSearchParams(parts.search, () => this.#set("search", this.#params.toString(), true))
        }
        #set(part, value, keepsParams) {
            const parts = host.changeUrl(this.#parts.href, part, String(value))
            if (keepsParams) this.#parts = parts
            else this.#read(parts, value)
        }
        get searchParams() {
            return this.#params
        }
        toString() {
            return this.href
        }
        toJSON() {
            return this.href
        }
        static canParse(address, base) {
            return !!host.parseUrl(String(address), isNone(base) ? undefined : String(base))
        }
        static {
            for (const part of ["href", "protocol", "username", "password", "host", "hostname", "port", "pathname", "search", "hash"]) {
                Object.defineProperty(this.prototype, part, {
                    get() {
                        return this.#parts[part]
                    },
                    set(value) {
                        this.#set(part, value, false)
                    },
                    enumerable: true,
                })
            }
            Object.defineProperty(this.prototype, "origin", {
                get() {
                    return this.#parts.origin
                },
                enumerable: true,
            })
        }
    }
    g.URL = URL
    g.URLSearchParams = URLSearchParams

    const modules = { buffer: { Buffer }, url: { URL, URLSearchParams } }
    g.require = name => {
        const module = modules[String(name).replace(/^node:/, "")]
        if (!module) throw new Error(`Cannot find module '${name}'`)
        return module
    }

    // --- the console, timers and waiting --------------------------------------------

    function describe(v) {
        if (v === undefined) return "undefined"
        if (v instanceof Error) return `${v.message}\n${v.stack ?? ""}`
        if (typeof v === "object") {
            try {
                return JSON.stringify(v) ?? String(v)
            } catch {
                return String(v)
            }
        }
        return String(v)
    }
    const log = level => (...args) => host.log(level, args.map(describe).join(" "))
    g.console = { log: log("info"), info: log("info"), debug: log("info"), warn: log("warn"), error: log("error") }

    const waiting = new Map()
    let lastId = 0
    function wait(entry) {
        waiting.set(++lastId, entry)
        return lastId
    }

    function startTimer(fn, ms, every, args) {
        if (typeof fn !== "function") throw new TypeError("a function is expected")
        const delay = Math.max(Number(ms) || 0, every ? 1 : 0)
        const id = wait({ fn, args, every: every ? delay : null })
        host.timer(id, delay)
        return id
    }
    g.setTimeout = (fn, ms, ...args) => startTimer(fn, ms, false, args)
    g.setInterval = (fn, ms, ...args) => startTimer(fn, ms, true, args)
    g.setImmediate = (fn, ...args) => startTimer(fn, 0, false, args)
    g.clearTimeout = g.clearInterval = g.clearImmediate = id => void waiting.delete(id)
    g.queueMicrotask ??= fn => void Promise.resolve().then(fn)

    // --- requests -----------------------------------------------------------------

    class FormData {
        #entries = []

        append(name, value) {
            this.#entries.push([String(name), value])
        }
        set(name, value) {
            this.delete(name)
            this.append(name, value)
        }
        delete(name) {
            this.#entries = this.#entries.filter(([k]) => k !== String(name))
        }
        get(name) {
            return this.getAll(name)[0] ?? null
        }
        getAll(name) {
            return this.#entries.filter(([k]) => k === String(name)).map(([, v]) => v)
        }
        has(name) {
            return this.getAll(name).length > 0
        }
        entries() {
            return this.#entries.slice()
        }
        keys() {
            return this.#entries.map(([k]) => k)
        }
        values() {
            return this.#entries.map(([, v]) => v)
        }
    }
    g.FormData = FormData

    /** A form as the body of a request, and its content type. */
    function encodeForm(form) {
        const boundary = `----form${Math.random().toString(16).slice(2)}${Math.random().toString(16).slice(2)}`
        const parts = []
        for (const [name, value] of form.entries()) {
            const quoted = name.replace(/"/g, "%22")
            const file = isBytes(value) ? `; filename="${quoted}"\r\nContent-Type: application/octet-stream` : ""
            parts.push(Buffer.from(`--${boundary}\r\nContent-Disposition: form-data; name="${quoted}"${file}\r\n\r\n`))
            parts.push(isBytes(value) ? toBytes(value) : Buffer.from(String(value)))
            parts.push(Buffer.from("\r\n"))
        }
        parts.push(Buffer.from(`--${boundary}--\r\n`))
        return [Buffer.concat(parts), `multipart/form-data; boundary=${boundary}`]
    }

    function encodeBody(body) {
        if (isNone(body)) return [undefined, ""]
        if (typeof body === "string" || isBytes(body)) return [toBytes(body), ""]
        if (body instanceof FormData) return encodeForm(body)
        if (body instanceof URLSearchParams) return [toBytes(body.toString()), "application/x-www-form-urlencoded"]
        if (typeof body === "object") return [toBytes(JSON.stringify(body)), "application/json"]
        return [toBytes(String(body)), ""]
    }

    function responseOf(answer, body) {
        let text
        return {
            ...answer,
            ok: answer.status >= 200 && answer.status < 300,
            body,
            contentLength: body.length,
            text: () => (text ??= host.text(body)),
            json() {
                try {
                    return JSON.parse(this.text())
                } catch {
                    return null
                }
            },
            arrayBuffer: () => body.slice().buffer,
        }
    }

    g.fetch = (address, options) =>
        new Promise((resolve, reject) => {
            const { method, headers, timeout, redirect, body, noCloudflareBypass } = options ?? {}
            const [bytes, type] = encodeBody(body)
            const request = { url: String(address), method: String(method ?? "GET").toUpperCase(), headers: {} }
            for (const [name, value] of Object.entries(headers ?? {})) {
                if (!isNone(value)) request.headers[name] = String(value)
            }
            if (type && !Object.keys(request.headers).some(name => name.toLowerCase() === "content-type")) {
                request.headers["Content-Type"] = type
            }
            if (timeout > 0) request.timeout = Math.round(timeout)
            if (redirect) request.redirect = String(redirect)
            if (noCloudflareBypass) request.plain = true
            host.fetch(wait({ resolve, reject }), JSON.stringify(request), bytes)
        })

    // --- a browser --------------------------------------------------------------------

    /** What's told of the events in the browser's pages, by their numbers. */
    const browserListeners = new Map()

    const browse = order =>
        new Promise((resolve, reject) => {
            if (!host.browse) throw new Error("Plugins can't use ChromeDP in Sabiko")
            host.browse(wait({ resolve, reject }), JSON.stringify(order))
        })

    async function newBrowser(options) {
        const { userAgent, timeout, headless } = options ?? {}
        const opening = { do: "open", userAgent: String(userAgent ?? ""), timeout: Math.max(0, Math.round(timeout || 0)) }
        const tab = await browse({ ...opening, isSeen: headless === false })
        const order = (name, about) => browse({ do: name, tab, ...about })
        const read = what => selector => order("read", { selector: String(selector), what })
        const listen = listener => {
            if (!browserListeners.has(tab)) {
                browserListeners.set(tab, [])
                order("listen").catch(e => console.warn(messageOf(e)))
            }
            browserListeners.get(tab).push(listener)
        }
        return {
            navigate: url => order("navigate", { url: String(url) }),
            waitVisible: selector => order("wait", { selector: String(selector), isSeen: true }),
            waitReady: selector => order("wait", { selector: String(selector), isSeen: false }),
            click: selector => order("click", { selector: String(selector) }),
            sendKeys: (selector, text) => order("type", { selector: String(selector), text: String(text) }),
            evaluate: script => order("evaluate", { script: String(script) }),
            innerHTML: read("e.innerHTML"),
            outerHTML: read("e.outerHTML"),
            text: read("e.innerText"),
            attribute: (selector, name) => read(`e.getAttribute(${JSON.stringify(String(name))})`)(selector),
            screenshot: selector => order("picture", { selector: String(selector) }),
            fullScreenshot: () => order("picture"),
            sleep: ms => new Promise(resolve => setTimeout(resolve, ms)),
            listenBrowser: listen,
            listenTarget: listen,
            executeCDP: (method, params) => order("call", { method: String(method), params: params ?? {} }),
            close() {
                browserListeners.delete(tab)
                return order("close")
            },
        }
    }

    /** Opens a page, and closes it once `use` is done with it. */
    async function inBrowser(url, options, use) {
        const browser = await newBrowser(options)
        try {
            await browser.navigate(url)
            if (options?.waitSelector) await browser.waitVisible(options.waitSelector)
            if (options?.waitDuration > 0) await browser.sleep(options.waitDuration)
            return await use(browser)
        } finally {
            await browser.close()
        }
    }

    g.ChromeDP = {
        newBrowser,
        scrape: (url, options) => inBrowser(url, options, browser => browser.outerHTML("html")),
        screenshot: (url, options) => inBrowser(url, options, browser => browser.fullScreenshot()),
        evaluate: (url, script, options) => inBrowser(url, options, browser => browser.evaluate(script)),
    }

    // --- web pages ------------------------------------------------------------------

    /** Elements of a page, as goquery and jQuery have them. */
    class Selection {
        #page
        #nodes

        constructor(page, nodes, previous) {
            this.#page = page
            this.#nodes = nodes
            this.end = () => previous ?? new Selection(page, [])
        }
        #with(nodes) {
            const inOrder = [...new Set(nodes)].sort((a, b) => a - b)
            return new Selection(this.#page, inOrder, this)
        }
        /** What `step` leads to from each element, if it fits. */
        #each(step, selector) {
            const nodes = this.#nodes.flatMap(node => step(node))
            return this.#with(isNone(selector) ? nodes : nodes.filter(node => this.#page.matches(node, String(selector))))
        }
        #walk(next, until) {
            return node => {
                const found = []
                for (let at = next(node); at !== undefined; at = next(at)) {
                    if (!isNone(until) && this.#page.matches(at, String(until))) break
                    found.push(at)
                }
                return found
            }
        }
        #test(what) {
            if (typeof what === "function") return (node, i) => !!what(i, this.#one(node))
            return node => this.#page.matches(node, String(what))
        }
        #one(node) {
            return new Selection(this.#page, [node], this)
        }
        #next = node => this.#page.next(node)
        #prev = node => this.#page.prev(node)
        #parent = node => this.#page.parent(node)

        length = () => this.#nodes.length
        text = () => this.#nodes.map(node => this.#page.text(node)).join("")
        html = () => (this.#nodes.length ? this.#page.html(this.#nodes[0]) : null)
        outerHtml = () => (this.#nodes.length ? this.#page.outerHtml(this.#nodes[0]) : "")
        attrs = () => (this.#nodes.length ? this.#page.attrs(this.#nodes[0]) : {})
        attr = name => this.attrs()[name]
        data(name) {
            const attrs = this.attrs()
            if (!isNone(name)) return attrs[`data-${name}`]
            return Object.fromEntries(Object.entries(attrs).filter(([k]) => k.startsWith("data-")))
        }

        find = selector => this.#each(node => this.#page.find(node, String(selector)))
        children = selector => this.#each(node => this.#page.children(node), selector)
        contents = () => this.#each(node => this.#page.contents(node))
        contentsFiltered = selector => this.#each(node => this.#page.contents(node), selector)
        parent = selector => this.#each(node => this.#parent(node) ?? [], selector)
        parents = selector => this.#each(this.#walk(this.#parent), selector)
        parentsUntil = (until, selector) => this.#each(this.#walk(this.#parent, until), selector)
        closest = selector =>
            this.#each(node => [node, ...this.#walk(this.#parent)(node)].find(at => this.#page.matches(at, String(selector))) ?? [])
        next = selector => this.#each(node => this.#next(node) ?? [], selector)
        nextAll = selector => this.#each(this.#walk(this.#next), selector)
        nextUntil = (until, selector) => this.#each(this.#walk(this.#next, until), selector)
        prev = selector => this.#each(node => this.#prev(node) ?? [], selector)
        prevAll = selector => this.#each(this.#walk(this.#prev), selector)
        prevUntil = (until, selector) => this.#each(this.#walk(this.#prev, until), selector)
        siblings = selector =>
            this.#each(node => [...this.#walk(this.#prev)(node), ...this.#walk(this.#next)(node)], selector)

        first = () => this.eq(0)
        last = () => this.eq(-1)
        eq = i => this.#with(this.#nodes.slice(i, i === -1 ? undefined : i + 1))
        filter = what => this.#with(this.#nodes.filter(this.#test(what)))
        not(what) {
            const test = this.#test(what)
            return this.#with(this.#nodes.filter((node, i) => !test(node, i)))
        }
        is = what => this.#nodes.some(this.#test(what))
        has = selector => this.#with(this.#nodes.filter(node => this.#page.find(node, String(selector)).length))
        /** Ends early when the function returns `false`. */
        each(fn) {
            this.#nodes.every((node, i) => fn(i, this.#one(node)) !== false)
        }
        map = fn => this.#nodes.map((node, i) => fn(i, this.#one(node)))
    }

    g.Doc = function (html) {
        return new Selection(host.parseHtml(String(html)), [0])
    }
    g.LoadDoc = html => {
        const page = new Selection(host.parseHtml(String(html)), [0])
        return what => (what instanceof Selection ? what : page.find(what))
    }

    // --- CryptoJS, as far as extensions use it ------------------------------------------

    function wordArray(bytes, iv) {
        return {
            __bytes: bytes,
            ...(iv && { iv }),
            sigBytes: bytes.length,
            toString: encoding => (encodings[encoding?.__encoder] ?? encodings.Base64).stringify(bytes),
        }
    }
    const keyBytes = v => toBytes(v?.__bytes ?? v)
    const fittingKey = key => ([16, 24, 32].includes(key.length) ? key : host.sha256(key))
    const join = (...parts) => Uint8Array.from(Buffer.concat(parts))

    /** OpenSSL's way to make a key and an IV out of a password. */
    function deriveKey(password, salt) {
        let made = new Uint8Array(0)
        let last = made
        while (made.length < 48) {
            last = host.md5(join(last, password, salt))
            made = join(made, last)
        }
        return [made.slice(0, 32), made.slice(32, 48)]
    }

    g.CryptoJS = {
        AES: {
            encrypt(message, key, config) {
                const isOwn = isNone(config?.iv)
                const iv = isOwn ? host.randomBytes(16) : keyBytes(config.iv)
                const encrypted = host.encrypt(keyBytes(message), fittingKey(keyBytes(key)), iv)
                return wordArray(isOwn ? join(iv, encrypted) : encrypted, iv)
            },
            decrypt(message, key, config) {
                let bytes = typeof message === "string" ? host.fromBase64(message) : keyBytes(message)
                if (!bytes) throw new Error("invalid base64 ciphertext")
                const password = keyBytes(key)
                if (!isNone(config?.iv)) return wordArray(host.decrypt(bytes, fittingKey(password), keyBytes(config.iv)))
                if (latin1.stringify(bytes.slice(0, 8)) === "Salted__") {
                    const [derived, iv] = deriveKey(password, bytes.slice(8, 16))
                    return wordArray(host.decrypt(bytes.slice(16), derived, iv))
                }
                if (bytes.length < 16) throw new Error("ciphertext too short")
                return wordArray(host.decrypt(bytes.slice(16), fittingKey(password), bytes.slice(0, 16)))
            },
        },
        enc: Object.fromEntries(
            Object.entries(encodings).map(([name, { parse, stringify }]) => [
                name,
                { __encoder: name, parse: s => parse(String(s)), stringify: v => stringify(keyBytes(v)) },
            ]),
        ),
    }

    // --- what's kept -----------------------------------------------------------------

    /** Values as JSON: whoever gets one may change it without changing what's kept. */
    const parsed = json => (isNone(json) ? undefined : JSON.parse(json))

    const kept = new Map()
    const watchers = new Map()
    function keep(key, json) {
        kept.set(key, json)
        for (const fn of watchers.get(key) ?? []) g.setTimeout(fn, 0, parsed(json))
    }
    const readKept = key => parsed(kept.get(key))
    const allKept = () => Object.fromEntries([...kept].map(([key, json]) => [key, parsed(json)]))
    const keptValues = () => [...kept.values()].map(parsed)
    const store = {
        get: readKept,
        getUnsafe: readKept,
        set(key, value) {
            const json = JSON.stringify(value)
            if (json === undefined) kept.delete(key)
            else keep(key, json)
        },
        has: key => kept.has(key),
        remove: key => void kept.delete(key),
        removeAll: () => kept.clear(),
        reset: () => kept.clear(),
        length: () => kept.size,
        getAll: allKept,
        getAllUnsafe: allKept,
        values: keptValues,
        valuesUnsafe: keptValues,
        getOrSet(key, make) {
            if (kept.has(key)) return readKept(key)
            const value = make()
            store.set(key, value)
            return value
        },
        setIfLessThanLimit(key, value, limit) {
            if (kept.size >= limit && !kept.has(key)) return false
            store.set(key, value)
            return true
        },
        marshalJSON: v => JSON.stringify(v) ?? "",
        unmarshalJSON(json) {
            for (const [key, value] of Object.entries(JSON.parse(json))) store.set(key, value)
        },
        watch(key, fn) {
            if (!watchers.has(key)) watchers.set(key, new Set())
            watchers.get(key).add(fn)
            return () => void watchers.get(key).delete(fn)
        },
    }
    g.$store = store

    const readStored = key => parsed(host.stored(String(key)))
    const storage = {
        get: readStored,
        getUnsafe: readStored,
        set: (key, value) => host.store(String(key), JSON.stringify(value)),
        remove: key => host.store(String(key), undefined),
        has: key => !isNone(host.stored(String(key))),
        keys: () => host.storedKeys(),
        clear: () => host.clearStored(),
        drop: () => host.clearStored(),
        watch: () => () => {},
    }
    // Not when it isn't allowed to.
    if (host.store) g.$storage = storage

    // --- Seanime's helpers -------------------------------------------------------------

    g.$getUserPreference = name => host.preference(String(name))
    g.$toString = v => (isBytes(v) ? host.text(toBytes(v)) : isNone(v) ? "" : typeof v === "object" ? (JSON.stringify(v) ?? "") : String(v))
    g.$toBytes = v => toBytes(v).slice()
    g.$toError = message => new Error(message)
    g.$sleep = ms => host.sleep(Number(ms) || 0)
    g.$isOffline = () => false
    g.$habari = { parse: name => JSON.parse(host.parseName(String(name))) }

    g.$clone = v => (v === undefined ? undefined : JSON.parse(JSON.stringify(v)))
    g.structuredClone ??= g.$clone
    g.$replace = (target, source) => {
        if (!target || typeof target !== "object") return
        for (const key of Object.keys(target)) delete target[key]
        Object.assign(target, source)
    }
    g.$unmarshal = (data, target) => {
        g.$replace(target, typeof data === "string" ? JSON.parse(data) : data)
        return target
    }
    g.$mutable = g.$await = g.$toPointer = v => v
    g.$arrayOf = () => []
    g.$unsafeGoroutine = fn => void g.setTimeout(fn, 0)
    g.$waitGroup = () => ({ add() {}, done() {}, wait() {} })
    const nothing = () => {}
    g.$debug = {
        ...g.console,
        enabled: false,
        inspect: g.console.log,
        mark: nothing,
        time: nothing,
        timeEnd: nothing,
        clear: nothing,
    }

    g.$torrentUtils = {
        getMagnetLinkFromTorrentData() {
            throw new Error("Reading .torrent files isn't supported in Sabiko")
        },
    }

    const numberIn = pattern => text => {
        const found = pattern.exec(String(text))
        return found ? Number(found.slice(1).find(group => group !== undefined)) : -1
    }
    const seasonIn = numberIn(/\b(?:season|s)\s*0*(\d{1,2})\b|\b(\d{1,2})(?:st|nd|rd|th)\s+season\b|(\d{1,2})期/i)
    const partIn = numberIn(/\b(?:part|cour)\s*(\d{1,2})\b|\b(\d{1,2})(?:st|nd|rd|th)\s+(?:part|cour)\b/i)
    const yearIn = numberIn(/\b(19\d{2}|20\d{2})\b/)
    const ordinal = n => {
        const isTeen = n % 100 >= 11 && n % 100 <= 13
        return n + ((!isTeen && { 1: "st", 2: "nd", 3: "rd" }[n % 10]) || "th")
    }
    const wordsOf = title => host.normalizeTitle(String(title)).split(" ").filter(Boolean)
    g.$scannerUtils = {
        normalizeTitle(title) {
            const normalized = host.normalizeTitle(String(title))
            const season = seasonIn(title)
            return {
                original: title,
                normalized,
                cleanBaseTitle: normalized,
                denoisedTitle: normalized,
                tokens: wordsOf(title),
                season,
                part: partIn(title),
                year: yearIn(title),
                isMain: season <= 1,
            }
        },
        compareTitles: (a, b) => host.similarity(String(a), String(b)),
        extractSeasonNumber: seasonIn,
        extractPartNumber: partIn,
        extractYear: yearIn,
        findBestMatch(target, candidates) {
            const scored = candidates.map(c => [host.similarity(String(target), String(c)), c])
            return scored.reduce((best, next) => (next[0] > best[0] ? next : best), [-1, ""])[1]
        },
        getSignificantTokens: wordsOf,
        buildSearchQuery: title => host.normalizeTitle(String(title)),
        sanitizeQuery: query => String(query).replace(/[|()"-]/g, " ").split(/\s+/).filter(Boolean).join(" "),
        buildAdvancedQuery: titles => (titles.length === 1 ? titles[0] : `(${titles.join(" | ")})`),
        buildSeasonQuery(title, n) {
            const padded = String(n).padStart(2, "0")
            return n <= 1 ? title : `(${title} S${padded} | ${title} Season ${n} | ${title} ${ordinal(n)} Season)`
        },
        buildPartQuery: (title, n) => (n <= 1 ? title : `(${title} Part ${n} | ${title} ${ordinal(n)} Cour)`),
        buildSmartSearchTitles(titles) {
            const byName = new Map()
            for (const title of titles.map(t => t.trim()).filter(Boolean)) {
                const name = title.toLowerCase()
                if (!byName.has(name)) byName.set(name, title)
            }
            const first = numbers => numbers.find(n => n > 0) ?? -1
            return { titles: [...byName.values()], season: first(titles.map(seasonIn)), part: first(titles.map(partIn)) }
        },
    }

    // --- what Sabiko calls ----------------------------------------------------------------

    const messageOf = e => (typeof e?.message === "string" ? e.message : String(e ?? "it failed"))

    return {
        answered(id, answer, body) {
            const request = waiting.get(id)
            waiting.delete(id)
            request?.resolve(responseOf(JSON.parse(answer), body))
        },
        browsed(id, json, bytes) {
            const order = waiting.get(id)
            waiting.delete(id)
            order?.resolve(bytes ?? JSON.parse(json))
        },
        inBrowser(tab, event) {
            for (const listener of browserListeners.get(tab) ?? []) {
                try {
                    listener(JSON.parse(event))
                } catch (e) {
                    console.error(messageOf(e))
                }
            }
        },
        failed(id, message) {
            const request = waiting.get(id)
            waiting.delete(id)
            request?.reject(new Error(message))
        },
        due(id) {
            const timer = waiting.get(id)
            if (!timer) return
            if (timer.every === null) waiting.delete(id)
            else host.timer(id, timer.every)
            timer.fn(...timer.args)
        },
        /** Calls a method of the extension's provider with arguments as JSON. */
        async call(id, Provider, method, args) {
            try {
                const provider = new Provider()
                if (typeof provider[method] !== "function") throw new Error(`the provider has no ${method}()`)
                const result = await provider[method](...JSON.parse(args))
                host.done(id, JSON.stringify(result) ?? "null")
            } catch (e) {
                host.gaveUp(id, messageOf(e))
            }
        },
    }
})
