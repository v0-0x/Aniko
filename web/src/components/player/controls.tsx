import { RotateCcw, RotateCw } from "lucide-react"
import { forwardRef, useEffect, useState } from "react"
import { qs } from "@/lib/api"
import { cn, formatDuration } from "@/lib/utils"

// One of the player's buttons. on: what it opens is open, or what it turns
// on is on (a line under it, as under the open page in Aniko's bar).
export const CtrlButton = forwardRef<HTMLButtonElement, { label: string; small?: boolean; on?: boolean } & React.ButtonHTMLAttributes<HTMLButtonElement>>(function CtrlButton(
    { children, label, small, on, className, ...rest },
    ref,
) {
    return (
        <button
            ref={ref}
            title={label}
            aria-label={label}
            {...rest}
            className={cn("relative grid shrink-0 place-items-center rounded-lg text-white/85 transition hover:bg-white/10 hover:text-white active:scale-95 disabled:pointer-events-none disabled:opacity-30", small ? "size-8" : "size-10", className)}
        >
            {children}
            {on && <span aria-hidden className="absolute inset-x-0 bottom-1 mx-auto h-0.5 w-3.5 rounded-full bg-brand" />}
        </button>
    )
})

// 10 seconds back or forward: the arrow with its 10 in it.
export function Ten({ back, className }: { back?: boolean; className?: string }) {
    const Icon = back ? RotateCcw : RotateCw
    return (
        <span className={cn("relative grid size-6 place-items-center", className)}>
            <Icon className="size-full stroke-[1.5]" />
            <span className="absolute text-[8px] leading-none font-bold">10</span>
        </span>
    )
}

export function VolumeSlider({ value, max, onChange }: { value: number; max: number; onChange: (v: number) => void }) {
    return (
        <input
            type="range"
            aria-label="Volume"
            min={0}
            max={max}
            step={0.01}
            value={value}
            onChange={e => onChange(Number(e.target.value))}
            // The keys go back to the player (they'd be the slider's).
            onPointerUp={e => e.currentTarget.blur()}
            className="player-range w-20"
            style={{ "--at": `${(value / max) * 100}%` } as React.CSSProperties}
        />
    )
}

type Part = { start: number; end: number; name: string }

// The seek bar: click or drag along it. In parts, at the opening, the ending
// and recaps; over it, the time there (with a picture, for a file).
export function SeekBar({
    time,
    total,
    buffered,
    parts,
    seeking,
    path,
    aspect,
    mini,
    onSeek,
    onDrag,
}: {
    time: number
    total: number
    buffered: number
    parts: Part[]
    seeking: number | null // where Left and Right are going
    path: string // the file, for its pictures; "" for none
    aspect: number
    mini: boolean
    onSeek: (t: number) => void
    onDrag: () => void // keeps the controls up
}) {
    const [hover, setHover] = useState<number | null>(null)
    const [drag, setDrag] = useState<number | null>(null)
    const [thumbFails, setThumbFails] = useState(0)
    const at = (e: React.PointerEvent) => {
        const r = e.currentTarget.getBoundingClientRect()
        return Math.min(1, Math.max(0, (e.clientX - r.left) / r.width)) * total
    }
    const shown = drag ?? time
    const preview = drag ?? hover ?? seeking
    // A picture each 10 seconds.
    const thumbStep = useDebounced(preview === null ? null : Math.floor(preview / 10) * 10, 120)
    const thumbs = !!path && !mini && thumbFails < 3
    const cuts = total > 0 ? [...new Set([0, ...parts.flatMap(p => [p.start, p.end]).filter(t => t > 1 && t < total - 1), total])].sort((a, b) => a - b) : [0, 1]
    const pct = (t: number) => (total > 0 ? Math.min(100, Math.max(0, (t / total) * 100)) : 0)
    const partAt = preview === null ? undefined : parts.find(p => preview >= p.start && preview < p.end)
    return (
        <div
            className={cn("group/seek relative cursor-pointer touch-none", mini ? "h-4" : "h-6")}
            onPointerDown={e => {
                if (total <= 0 || e.button !== 0) return
                e.currentTarget.setPointerCapture(e.pointerId)
                setDrag(at(e))
            }}
            onPointerMove={e => {
                if (total <= 0) return
                if (drag !== null) {
                    setDrag(at(e))
                    onDrag()
                } else if (e.pointerType === "mouse") setHover(at(e))
            }}
            onPointerUp={e => {
                if (drag === null) return
                onSeek(at(e))
                setDrag(null)
            }}
            onPointerCancel={() => setDrag(null)}
            onPointerLeave={() => setHover(null)}
        >
            {cuts.slice(1).map((end, i) => {
                const start = cuts[i]
                const fill = (t: number) => `${Math.min(100, Math.max(0, ((t - start) / (end - start)) * 100))}%`
                const last = i === cuts.length - 2
                return (
                    <div
                        key={start}
                        className={cn("absolute top-1/2 h-1 -translate-y-1/2 overflow-hidden rounded-full bg-white/25 transition-[height] duration-150 group-hover/seek:h-1.5", drag !== null && "h-1.5")}
                        style={total > 0 ? { left: `${pct(start)}%`, width: `calc(${pct(end) - pct(start)}% - ${last ? 0 : 3}px)` } : { left: 0, right: 0 }}
                    >
                        <div className="absolute inset-y-0 left-0 bg-white/30" style={{ width: total > 0 ? fill(buffered) : 0 }} />
                        <div className="absolute inset-y-0 left-0 bg-brand" style={{ width: total > 0 ? fill(shown) : 0 }} />
                    </div>
                )
            })}
            <div
                className={cn("absolute top-1/2 size-3.5 -translate-x-1/2 -translate-y-1/2 rounded-full bg-brand shadow transition-transform", drag === null && "scale-0 group-hover/seek:scale-100")}
                style={{ left: `${pct(shown)}%` }}
            />
            {preview !== null && total > 0 && (
                <div
                    className="pointer-events-none absolute bottom-full mb-1 flex -translate-x-1/2 flex-col items-center gap-1.5"
                    style={{ left: `clamp(${thumbs ? 6.5 : 2}rem, ${pct(preview)}%, calc(100% - ${thumbs ? 6.5 : 2}rem))` }}
                >
                    {thumbs && (
                        <div className="w-52 overflow-hidden rounded-lg bg-black/80 shadow-2xl ring-1 ring-white/15" style={{ aspectRatio: String(aspect) }}>
                            {thumbStep !== null && (
                                <img
                                    src={`/api/local/thumb${qs({ path, t: thumbStep })}`}
                                    alt=""
                                    className="size-full object-cover"
                                    onLoad={() => thumbFails && setThumbFails(0)}
                                    onError={() => setThumbFails(n => n + 1)}
                                />
                            )}
                        </div>
                    )}
                    <p className="text-xs font-medium whitespace-nowrap text-white tabular-nums [text-shadow:0_1px_4px_rgb(0_0_0/0.9)]">
                        {partAt && <span className="text-white/70 capitalize">{partAt.name} · </span>}
                        {formatDuration(preview)}
                    </p>
                </div>
            )}
        </div>
    )
}

// value, once it stopped changing for ms.
function useDebounced<T>(value: T, ms: number): T {
    const [v, setV] = useState(value)
    useEffect(() => {
        const t = setTimeout(() => setV(value), ms)
        return () => clearTimeout(t)
    }, [value, ms])
    return v
}
