// app/src/network_extension.rs
#include <stddef.h>
#include <stdint.h>

/// Signs a message, writing at most `room` bytes of DER. Returns how many, or 0.
typedef size_t (*ad150_sign)(const uint8_t *message, size_t length, uint8_t *signature, size_t room);

int ad150_start(const char *dir, const uint8_t *public_key, ad150_sign sign);
int ad150_connect(void);
size_t ad150_report(uint8_t *out, size_t room);
void ad150_update_lists(void);
