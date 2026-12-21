export function wait_for_connection_change(wasOnline) {
    if (wasOnline !== navigator.onLine) return Promise.resolve();
    return new Promise(resolve => {
        const events = new AbortController();
        const wake = () => {
            clearTimeout(timer);
            events.abort();
            resolve();
        };
        const timer = setTimeout(wake, 2000);
        for (const event of ['online', 'offline']) {
            window.addEventListener(event, wake, { signal: events.signal });
        }
    });
}

export async function probe_server() {
    if (!navigator.onLine) return false;
    const probe = new AbortController();
    const stop = () => probe.abort();
    window.addEventListener('offline', stop, { once: true });
    const timeout = setTimeout(stop, 2000);
    try {
        return (await fetch('/health', { cache: 'no-store', signal: probe.signal })).ok && navigator.onLine;
    } catch {
        return false;
    } finally {
        clearTimeout(timeout);
        window.removeEventListener('offline', stop);
    }
}

export async function fetch_portal_pdf(path) {
    const response = await fetch(path, { cache: 'no-store', redirect: 'error' });
    return response.ok && response.headers.get('Content-Type')?.startsWith('application/pdf')
        ? response.blob()
        : null;
}

export function download_blob(blob, filename) {
    const url = URL.createObjectURL(blob);
    try {
        const link = document.createElement('a');
        link.href = url;
        link.download = filename;
        link.click();
        return true;
    } finally {
        setTimeout(() => URL.revokeObjectURL(url), 0);
    }
}

export async function download_patient_export(id) {
    try {
        const response = await fetch('/api/patients/' + encodeURIComponent(id) + '/export', { method: 'POST' });
        const filename = response.headers.get('Content-Disposition')?.split('"')[1];
        return !!(response.ok && filename && download_blob(await response.blob(), filename));
    } catch {
        return false;
    }
}
