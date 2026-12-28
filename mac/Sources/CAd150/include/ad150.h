// app/src/embedded.rs, network_extension.rs and lite.rs
#include <stddef.h>
#include <stdint.h>

/// Signs a message, writing at most `room` bytes of DER. Returns how many, or 0.
typedef size_t (*ad150_sign)(const uint8_t *message, size_t length, uint8_t *signature, size_t room);

size_t ad150_report(uint8_t *out, size_t room);
void ad150_update_lists(void);
void ad150_read_lists(void);

// The full version, in its network extension.
int ad150_start(const char *dir, const uint8_t *public_key, ad150_sign sign);
int ad150_connect(void);
int ad150_choose_page_scripts(const char *choice);

// ad150 Lite, in the app itself.
/// Gets what is at an address, writing at most `room` bytes. Returns how many, or 0.
typedef size_t (*ad150_fetch)(const char *address, uint8_t *out, size_t room);
int ad150_lite_start(const char *dir, ad150_fetch fetch);
