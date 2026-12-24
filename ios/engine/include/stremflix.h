// C interface of the iOS engine (src/ffi.rs). Every string is UTF-8.
#ifndef STREMFLIX_H
#define STREMFLIX_H

#include <stdbool.h>

typedef struct SfEngine SfEngine;

// `json` is {"ok": <result>} or {"error": "<message>"}, valid only during the call.
// Runs on a background thread, exactly once per sf_call.
typedef void (*sf_callback)(void *context, const char *json);

// Opens the engine with its data in `data_dir`. Returns NULL on failure and, when `error` is not NULL,
// stores a message there to free with sf_string_free. `dht` false finds torrent peers through trackers only.
SfEngine *sf_engine_open(const char *data_dir, bool dht, char **error);

// Runs `method` (see Request in src/lib.rs) with a JSON object of parameters, or NULL for none.
void sf_call(const SfEngine *engine, const char *method, const char *params, void *context, sf_callback callback);

// Stops the engine. Calls still running are answered with an error. No sf_call may run during or after this.
// Blocks for up to 2 seconds; never call it from a callback.
void sf_engine_close(SfEngine *engine);

void sf_string_free(char *string);

#endif
