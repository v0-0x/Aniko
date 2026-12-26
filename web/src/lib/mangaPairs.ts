// Which pages of a manga show side by side.

// What a page's image tells once it has loaded.
export type PageLook = {
    // Width over height.
    ratio: number
    // Where its art runs off the page: above 0 the left edge, below 0 the
    // right one, 0 both or neither. In print that's the outer edge, so a page
    // whose art runs off on the left is the left one of two.
    edge: number
    // An ad or credits banner: a low strip, left out of the pages.
    banner: boolean
}

// A strip rather than a page: a slice of one (some sites cut pages up), a
// banner, or a webtoon's long image.
export const isStrip = (ratio: number) => ratio > 2.5 || ratio < 0.4

let canvas: CanvasRenderingContext2D | null = null

export function lookAt(img: HTMLImageElement): PageLook {
    const w = img.naturalWidth
    const h = img.naturalHeight
    const ratio = w / h
    let edge = 0
    try {
        canvas ??= Object.assign(document.createElement("canvas"), { width: 6, height: 200 }).getContext("2d", { willReadFrequently: true })
        if (canvas && ratio <= 1) {
            // Three columns of each side, just inside the image's border.
            const inset = Math.round(w * 0.004)
            canvas.drawImage(img, inset, 0, 3, h, 0, 0, 3, 200)
            canvas.drawImage(img, w - inset - 3, 0, 3, h, 3, 0, 3, 200)
            const px = canvas.getImageData(0, 0, 6, 200).data
            const ink = (x: number) => {
                let n = 0
                for (let y = 0; y < 200; y++) if (px[(y * 6 + x) * 4 + 1] < 235) n++
                return n / 200
            }
            edge = ink(1) - ink(4)
            if (Math.abs(edge) < 0.1) edge = 0
        }
    } catch {
        // Not readable: the page is paired by its place alone.
    }
    return { ratio, edge, banner: ratio > 2.5 && h < 600 }
}

// Pairs pages (their indexes) like the printed book. A page wider than it is
// tall is two pages already and stays alone, and so does the first one (the
// cover). What's between is paired so that art running off a page does so on
// the outside: a credits page or a color page put in by whoever scanned it
// would shift every pair after it by one, and split art drawn across two
// pages. Without such art to tell, a page left over is the first after the
// cover or a wide page, since the one before a wide page is always a second.
// shifted: the other way round, for when that's wrong.
export function pairUp(ids: number[], look: (i: number) => PageLook | undefined, rtl: boolean, shifted: boolean) {
    const n = ids.length
    const wide = ids.map(i => (look(i)?.ratio ?? 0) > 1)
    // Above 0: the second page of a pair; below 0: the first.
    const second = ids.map(i => (look(i)?.edge ?? 0) * (rtl ? 1 : -1))
    // What it costs to leave a page alone, and to pair it with the next.
    const alone = (k: number) => (wide[k] || k === 0 || k === n - 1 ? 0 : k === 1 || wide[k - 1] ? 0.3 : 1.5)
    const paired = (k: number) =>
        k + 1 >= n || wide[k] || wide[k + 1] ? Infinity : (k === 0 && second[0] >= 0 ? 0.4 : 0) + Math.max(0, second[k]) + Math.max(0, -second[k + 1])
    const best = new Array<number>(n + 2).fill(0)
    const pair = new Array<boolean>(n).fill(false)
    for (let k = n - 1; k >= 0; k--) {
        const a = alone(k) + best[k + 1]
        const b = paired(k) + best[k + 2]
        pair[k] = b <= a
        best[k] = Math.min(a, b)
    }
    const out: number[][] = []
    // Where the pages since the last wide one start, and whether by a pair.
    let start = 0
    let byPair = false
    for (let k = 0; k < n; k += out[out.length - 1].length) {
        if (k === 0 || wide[k - 1]) [start, byPair] = [k, pair[k]]
        const two = shifted ? !wide[k] && k + 1 < n && !wide[k + 1] && (k > start || !byPair) : pair[k]
        out.push(two ? [ids[k], ids[k + 1]] : [ids[k]])
    }
    return out
}
