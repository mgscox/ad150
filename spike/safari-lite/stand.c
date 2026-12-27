// Stands in for ad150 Lite's app: its blocker, with its files in a folder.
//   usage: stand FOLDER      each line on stdin is answered with a report, and "lists"
//   has it read the choice of lists first
#include "ad150.h"
#include <stdio.h>
#include <string.h>

// The tests bring their own rules, so there is nothing to fetch.
static size_t fetch(const char *address, uint8_t *out, size_t room) { return 0; }

int main(int count, char **arguments) {
  static uint8_t room[65536];
  char line[64];
  setvbuf(stdout, NULL, _IOLBF, 0);
  if (count != 2 || ad150_lite_start(arguments[1], fetch) != 0) return 1;
  puts("{\"event\":\"started\"}");
  while (fgets(line, sizeof line, stdin)) {
    if (strcmp(line, "lists\n") == 0) ad150_read_lists();
    printf("%.*s\n", (int)ad150_report(room, sizeof room), room);
  }
  return 0;
}
