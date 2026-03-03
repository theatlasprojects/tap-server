"use client";

import Image from "next/image";
import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import QRCode from "qrcode";
import { AnimatePresence, motion } from "framer-motion";
import { QrCode } from "lucide-react";

type ServerReady = {
    url: string;
    port: number;
    token: string;
    device_name: string;
};

type RemoteAction = { action: string; detail?: string | null };

type AuthFailed = {
    reason: "missing" | "bad_format" | "forbidden" | "not_found" | "not_paired" | "paired_to_other";
    from?: string;
    path?: string;
};

type LogKind = "ready" | "action" | "auth_fail" | "info";

type LogItem = {
    id: string;
    ts: number;
    kind: LogKind;
    title: string;
    detail?: string;
};

function id() {
    return `${Date.now()}_${Math.random().toString(16).slice(2)}`;
}

function t(ts: number) {
    return new Date(ts).toLocaleTimeString([], {
        hour: "2-digit",
        minute: "2-digit",
        second: "2-digit",
    });
}

function chip(kind: LogKind) {
    if (kind === "ready") return "bg-emerald-500/12 text-emerald-200 ring-1 ring-emerald-500/20";
    if (kind === "action") return "bg-sky-500/12 text-sky-200 ring-1 ring-sky-500/20";
    if (kind === "auth_fail") return "bg-rose-500/12 text-rose-200 ring-1 ring-rose-500/20";
    return "bg-zinc-500/12 text-zinc-200 ring-1 ring-zinc-500/20";
}

function qrPayload(p: ServerReady) {
    return JSON.stringify({
        v: 1,
        url: p.url,
        token: p.token,
        ts: Date.now(),
    });
}

export default function Page() {
    const [server, setServer] = useState<ServerReady | null>(null);
    const [qrDataUrl, setQrDataUrl] = useState("");
    const [qrOpen, setQrOpen] = useState(false);
    const [qrHover, setQrHover] = useState(false);
    const [log, setLog] = useState<LogItem[]>([]);
    const [resetBusy, setResetBusy] = useState(false);
    const hoverTimer = useRef<number | null>(null);

    function push(kind: LogKind, title: string, detail?: string) {
        const item: LogItem = { id: id(), ts: Date.now(), kind, title, detail };
        setLog((prev) => [item, ...prev].slice(0, 40));
    }

    async function buildQr(p: ServerReady) {
        const url = await QRCode.toDataURL(qrPayload(p), {
            width: 720,
            margin: 1,
            errorCorrectionLevel: "M",
            color: { dark: "#000000", light: "#FFFFFF" },
        });
        setQrDataUrl(url);
    }

    async function doResetPairing() {
        try {
            setResetBusy(true);
            const updated = await invoke<ServerReady | null>("reset_pairing");
            if (updated) {
                setServer(updated);
                await buildQr(updated);
                push("info", "Pairing reset", "New QR token generated");
            }
        } catch (e) {
            push("auth_fail", "Reset failed", String((e as Error)?.message ?? e));
        } finally {
            setResetBusy(false);
        }
    }

    useEffect(() => {
        let unlistenReady: (() => void) | null = null;
        let unlistenAction: (() => void) | null = null;
        let unlistenAuth: (() => void) | null = null;

        (async () => {
            const current = await invoke<ServerReady | null>("get_server_ready");
            if (current) {
                setServer(current);
                await buildQr(current);
                push("ready", "Server ready", current.url);
            } else {
                push("info", "Starting…", "Waiting for server_ready");
            }

            unlistenReady = await listen<ServerReady>("server_ready", async (e) => {
                setServer(e.payload);
                await buildQr(e.payload);
                push("ready", "Server ready", e.payload.url);
            });

            unlistenAction = await listen<RemoteAction>("remote_action", (e) => {
                const a = e.payload.action;

                if (a === "keypress") {
                    const k = e.payload.detail ? `Key: ${e.payload.detail}` : "Key: —";
                    push("action", "Keypress", k);
                    return;
                }

                if (a === "paired") {
                    if (e.payload.action === "paired") {
                        setQrOpen(false);
                    }
                    push("action", "Paired", e.payload.detail ? `Phone: ${e.payload.detail}` : undefined);
                    return;
                }

                if (a === "unpaired") {
                    push("action", "Unpaired", e.payload.detail ? `From: ${e.payload.detail}` : undefined);
                    return;
                }

                if (a === "reset_pairing") {
                    push("info", "Pairing reset");
                    return;
                }

                push("action", "Command", e.payload.detail ? `${a} • ${e.payload.detail}` : a);
            });

            unlistenAuth = await listen<AuthFailed>("auth_failed", (e) => {
                const from = e.payload.from ? `from ${e.payload.from}` : "unknown sender";
                const path = e.payload.path ? ` • ${e.payload.path}` : "";
                push("auth_fail", "Blocked", `${e.payload.reason} • ${from}${path}`);
            });
        })();

        return () => {
            if (unlistenReady) unlistenReady();
            if (unlistenAction) unlistenAction();
            if (unlistenAuth) unlistenAuth();
        };
    }, []);

    function onPairEnter() {
        if (hoverTimer.current) window.clearTimeout(hoverTimer.current);
        hoverTimer.current = window.setTimeout(() => setQrHover(true), 70);
    }

    function onPairLeave() {
        if (hoverTimer.current) window.clearTimeout(hoverTimer.current);
        hoverTimer.current = window.setTimeout(() => setQrHover(false), 90);
    }

    const canShowQr = !!server && !!qrDataUrl;

    return (
        <main className="h-screen overflow-hidden bg-background text-foreground">
            <div className="mx-auto flex h-full max-w-5xl flex-col gap-8 px-8 py-10">
                <div className="grid grid-cols-1 items-stretch gap-10 md:grid-cols-2">
                    <header className="md:col-span-2">
                        <div className="flex items-start justify-between gap-6">
                            <div className="flex items-center gap-4">
                                <div className="relative h-11 w-11 overflow-hidden rounded-3xl ring-1 ring-zinc-700/50">
                                    <Image
                                        src="/atlas.png"
                                        alt="Atlas"
                                        fill
                                        priority
                                        className="object-cover bg-zinc-800/70"
                                    />
                                </div>
                                <div>
                                    <h1 className="text-2xl font-semibold tracking-tight">
                                        Atlas Tap
                                    </h1>
                                    <p className="text-sm text-zinc-400">
                                        by The Atlas Project
                                    </p>
                                </div>
                            </div>

                            <div className="pt-1 text-right">
                                <div className="text-xs text-zinc-500">
                                    {server ? server.device_name : "—"}
                                </div>
                                <div className="mt-1 text-xs text-zinc-500">
                                    {server ? server.port : "—"}
                                </div>
                            </div>
                        </div>
                    </header>

                    <div className="flex h-full flex-col">
                        <div className="rounded-3xl bg-zinc-900/35 p-6 ring-1 ring-zinc-800/60 h-full min-h-37">
                            <div className="flex items-center justify-between">
                                <div className="flex items-center gap-2">
                                    <span className="rounded-full bg-zinc-800/60 px-3 py-1 text-xs text-zinc-200 ring-1 ring-zinc-700/60">
                                        Status
                                    </span>
                                    {server ? (
                                        <span className="rounded-full bg-emerald-500/12 px-3 py-1 text-xs text-emerald-200 ring-1 ring-emerald-500/20">
                                            Online
                                        </span>
                                    ) : (
                                        <span className="rounded-full bg-amber-500/12 px-3 py-1 text-xs text-amber-200 ring-1 ring-amber-500/20">
                                            Starting
                                        </span>
                                    )}
                                </div>

                                <button
                                    type="button"
                                    onClick={doResetPairing}
                                    disabled={!server || resetBusy}
                                    className={[
                                        "rounded-full bg-zinc-900/35 px-3 py-1.5 text-xs text-zinc-300 ring-1 ring-zinc-800/60 transition",
                                        server && !resetBusy ? "hover:bg-zinc-900/50" : "opacity-60",
                                    ].join(" ")}
                                >
                                    {resetBusy ? "resetting…" : "Reset pairing"}
                                </button>
                            </div>

                            <div className="mt-5">
                                <div className="text-xs text-zinc-500">URL</div>
                                <div className="mt-1 select-text text-base font-medium text-zinc-100">
                                    {server ? server.url : "—"}
                                </div>
                            </div>
                        </div>
                    </div>

                    <div className="flex h-full flex-col">
                        <button
                            type="button"
                            disabled={!canShowQr}
                            onClick={() => setQrOpen(true)}
                            onMouseEnter={onPairEnter}
                            onMouseLeave={onPairLeave}
                            className={[
                                "w-full rounded-3xl bg-zinc-900/35 p-6 text-left ring-1 ring-zinc-800/60 transition",
                                "h-full min-h-37",
                                canShowQr ? "hover:bg-zinc-900/50" : "opacity-70",
                                qrHover && canShowQr ? "ring-zinc-700/80" : "",
                            ].join(" ")}
                        >
                            <div className="flex items-start justify-between gap-4">
                                <div className="flex items-center gap-3">
                                    <QrCode />
                                    <div>
                                        <div className="text-sm font-medium text-zinc-100">
                                            Pair device
                                        </div>
                                        <div className="text-xs text-zinc-500">
                                            {canShowQr
                                                ? (qrHover ? "Click to open QR" : "Quick pairing via QR")
                                                : "Waiting for server…"}
                                        </div>
                                    </div>
                                </div>

                                <span className="rounded-full bg-zinc-800/40 px-3 py-1 text-[11px] text-zinc-300 ring-1 ring-zinc-700/50">
                                    QR
                                </span>
                            </div>

                            <div className="mt-5 text-xs text-zinc-500">
                                {canShowQr
                                    ? "This code is only used once for pairing."
                                    : "QR will appear when the server is ready."}
                            </div>
                        </button>
                    </div>
                </div>

                <div className="flex min-h-0 flex-1 flex-col">
                    <div className="flex items-center justify-between">
                        <h2 className="text-sm font-medium text-zinc-200">
                            Activity
                        </h2>
                        <button
                            type="button"
                            onClick={() => setLog([])}
                            className="rounded-full bg-zinc-900/35 px-3 py-1.5 text-xs text-zinc-300 ring-1 ring-zinc-800/60 hover:bg-zinc-900/50"
                        >
                            clear
                        </button>
                    </div>

                    <div className="mt-3 min-h-0 flex-1 rounded-3xl bg-zinc-900/25 p-3 ring-1 ring-zinc-800/60">
                        <div className="h-full overflow-auto">
                            <AnimatePresence initial={false}>
                                {log.map((item) => (
                                    <motion.div
                                        key={item.id}
                                        initial={{ opacity: 0, y: -6 }}
                                        animate={{ opacity: 1, y: 0 }}
                                        exit={{ opacity: 0, y: -6 }}
                                        transition={{ duration: 0.16 }}
                                        className="rounded-2xl px-3 py-2 hover:bg-zinc-900/45"
                                    >
                                        <div className="flex items-center justify-between gap-3">
                                            <div className="flex items-center gap-2">
                                                <span className={`rounded-full px-2 py-1 text-[11px] ${chip(item.kind)}`}>
                                                    {item.kind}
                                                </span>
                                                <span className="text-sm text-zinc-200">
                                                    {item.title}
                                                </span>
                                            </div>
                                            <span className="text-[11px] text-zinc-500">
                                                {t(item.ts)}
                                            </span>
                                        </div>
                                        {item.detail && (
                                            <div className="mt-1 text-xs text-zinc-400">
                                                {item.detail}
                                            </div>
                                        )}
                                    </motion.div>
                                ))}
                            </AnimatePresence>

                            {log.length === 0 && (
                                <div className="px-3 py-10 text-center text-sm text-zinc-500">
                                    No events yet.
                                </div>
                            )}
                        </div>
                    </div>
                </div>
            </div>

            <AnimatePresence>
                {qrOpen && canShowQr && (
                    <>
                        <motion.button
                            type="button"
                            aria-label="Close QR"
                            initial={{ opacity: 0 }}
                            animate={{ opacity: 1 }}
                            exit={{ opacity: 0 }}
                            transition={{ duration: 0.15 }}
                            onClick={() => setQrOpen(false)}
                            className="fixed inset-0 z-40 cursor-default bg-black/55 backdrop-blur-[2px]"
                        />

                        <motion.div
                            initial={{ opacity: 0, y: 14, scale: 0.985 }}
                            animate={{ opacity: 1, y: 0, scale: 1 }}
                            exit={{ opacity: 0, y: 14, scale: 0.985 }}
                            transition={{ duration: 0.18 }}
                            className="fixed left-1/2 top-1/2 z-50 w-[min(520px,calc(100vw-48px))] -translate-x-1/2 -translate-y-1/2 rounded-3xl bg-zinc-900/85 p-5 ring-1 ring-zinc-800/80 shadow-2xl shadow-black/50 backdrop-blur"
                        >
                            <div className="flex items-start justify-between gap-4">
                                <div>
                                    <div className="text-sm font-medium text-zinc-100">
                                        Pairing QR
                                    </div>
                                    <div className="mt-1 text-xs text-zinc-500">
                                        Scan to pair.
                                    </div>
                                </div>
                                <button
                                    type="button"
                                    onClick={() => setQrOpen(false)}
                                    className="rounded-full bg-zinc-950/40 px-3 py-1.5 text-xs text-zinc-300 ring-1 ring-zinc-800/80 hover:bg-zinc-950/60"
                                >
                                    close
                                </button>
                            </div>

                            <div className="mt-4 flex justify-center">
                                <div className="w-full max-w-90">
                                    <div className="aspect-square w-full overflow-hidden rounded-2xl bg-white p-3 ring-1 ring-black/5">
                                        <Image
                                            src={qrDataUrl}
                                            alt="Pairing QR"
                                            width={720}
                                            height={720}
                                            unoptimized
                                            className="h-full w-full rounded-xl object-contain"
                                        />
                                    </div>
                                </div>
                            </div>

                            <div className="mt-4 rounded-2xl bg-zinc-950/35 p-3 ring-1 ring-zinc-800/70">
                                <div className="text-xs text-zinc-400">
                                    {server?.url}
                                </div>
                            </div>
                        </motion.div>
                    </>
                )}
            </AnimatePresence>
        </main>
    );
}