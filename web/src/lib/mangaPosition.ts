import { api, ApiError } from "./api"
import type { MangaPosition } from "./types"

const pending = new Map<number, MangaPosition>()
const sending = new Set<number>()
const retries = new Map<number, number>()
const storageKey = (id: number) => `aniko-pending-manga-position-${id}`

async function flush(id: number) {
    if (sending.has(id) || !pending.has(id)) return
    window.clearTimeout(retries.get(id))
    retries.delete(id)
    sending.add(id)
    try {
        let at: MangaPosition | undefined
        while ((at = pending.get(id))) {
            await api.put(`/api/manga/${id}/position`, at)
            if (pending.get(id) === at) {
                pending.delete(id)
                try {
                    if (localStorage.getItem(storageKey(id)) === JSON.stringify(at)) localStorage.removeItem(storageKey(id))
                } catch { /* Storage is optional. */ }
            }
        }
    } catch (e) {
        // Refused (not a position it takes): it would be again, so it goes.
        // Kept when the server didn't answer, or asks for its password.
        if (e instanceof ApiError && e.status >= 400 && e.status < 500 && ![401, 403, 408, 429].includes(e.status)) {
            pending.delete(id)
            try {
                localStorage.removeItem(storageKey(id))
            } catch { /* Storage is optional. */ }
        } else {
            retries.set(id, window.setTimeout(() => void flush(id), 15000))
        }
    } finally {
        sending.delete(id)
    }
}

window.addEventListener("online", () => { for (const id of pending.keys()) void flush(id) })

export function saveMangaPosition(id: number, at: MangaPosition) {
    pending.set(id, at)
    try {
        localStorage.setItem(storageKey(id), JSON.stringify(at))
    } catch { /* Keep the in-memory copy for this session. */ }
    void flush(id)
}

export async function readMangaPosition(id: number): Promise<MangaPosition | null> {
    if (!pending.has(id)) {
        try {
            const value = JSON.parse(localStorage.getItem(storageKey(id)) || "null")
            if (value && typeof value.chapterId === "string" && Number.isInteger(value.page)) pending.set(id, value)
        } catch { /* No usable pending save. */ }
    }
    const at = pending.get(id)
    if (at) {
        void flush(id)
        return at
    }
    return api.get(`/api/manga/${id}/position`)
}
