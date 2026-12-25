// Lets a file field open the web view's own file picker, and hands what was
// chosen to `src/components/file_input.rs`, piece by piece.
//
// The Rust side substitutes the __PLACEHOLDER__ tokens before evaluating this.
var field = document.querySelector('[data-file-input="__HANDLE__"]');
// Divisible by three, so that only the last piece has base64's filling.
var PIECE = 3 * 256 * 1024;

function base64Of(blob) {
    return new Promise(function (resolve, reject) {
        var reader = new FileReader();
        reader.onload = function () { resolve(reader.result.split(',')[1] || ''); };
        reader.onerror = function () { reject(reader.error); };
        reader.readAsDataURL(blob);
    });
}

// Says something, and whether to go on. The answer comes when it was dealt
// with.
async function tell(message) {
    dioxus.send(message);
    return await dioxus.recv();
}

async function handOver(files) {
    try {
        if (!await tell({ say: 'begin' })) return;
        for (var file of files) {
            if (!await tell({ say: 'file', name: file.name })) return;
            for (var at = 0; at < file.size; at += PIECE) {
                var data = await base64Of(file.slice(at, at + PIECE));
                if (!await tell({ say: 'piece', data: data })) return;
            }
        }
        await tell({ say: 'end' });
    } catch (error) {
        await tell({ say: 'failed', reason: String(error && error.message ? error.message : error) });
    }
}

if (field) {
    // Dioxus listens on the window for both.
    field.addEventListener('click', function (event) { event.stopPropagation(); });
    field.addEventListener('input', function (event) { event.stopPropagation(); });
    field.addEventListener('change', function (event) {
        event.stopPropagation();
        handOver(Array.from(field.files));
    });
    // As long as there is a field, there may be something to say.
    await new Promise(function (resolve) {
        var watch = setInterval(function () {
            if (!field.isConnected) {
                clearInterval(watch);
                resolve();
            }
        }, 1000);
    });
}
