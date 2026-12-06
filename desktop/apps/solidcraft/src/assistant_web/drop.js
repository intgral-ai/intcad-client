(() => {
    const windows = window.chrome?.webview;
    const post = (message) => window.ipc.postMessage(JSON.stringify(message));
    let filesOver = false;
    let movingDraftText = false;

    function setFilesOver(over) {
        if (filesOver === over) return;
        filesOver = over;
        post({ type: "file_drag_over", over });
    }

    window.addEventListener("dragstart", (event) => {
        movingDraftText = !!event.target.closest?.("textarea, input, [contenteditable=true]");
    }, true);
    window.addEventListener("dragend", () => { movingDraftText = false; }, true);

    window.addEventListener("dragover", (event) => {
        const data = event.dataTransfer;
        if (!event.isTrusted || !data) return;
        if (data.types.includes("Files")) {
            if (!windows?.postMessageWithAdditionalObjects) return;
            setFilesOver(true);
        } else if (movingDraftText || !data.types.includes("text/plain")) {
            return;
        }
        event.preventDefault();
        data.dropEffect = "copy";
    }, true);

    window.addEventListener("dragleave", (event) => {
        if (!event.relatedTarget) setFilesOver(false);
    }, true);

    window.addEventListener("drop", (event) => {
        const data = event.dataTransfer;
        if (!event.isTrusted || !data) return;
        setFilesOver(false);
        if (data.types.includes("Files")) {
            if (!windows?.postMessageWithAdditionalObjects || !data.files.length) return;
            event.preventDefault();
            windows.postMessageWithAdditionalObjects('{"type":"drop_files_native"}', data.files);
        } else if (!movingDraftText && data.types.includes("text/plain")) {
            event.preventDefault();
            event.stopPropagation();
            const text = data.getData("text/plain");
            if (text.trim()) {
                post(text.length > 64_000 ? { type: "drop_text", tooLong: true } : { type: "drop_text", text });
            }
        }
    }, true);
})();
