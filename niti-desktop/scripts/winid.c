// winid <pid...>: prints the CGWindowID of the largest layer-0 window (on screen or covered) owned by any given pid.
#include <CoreGraphics/CoreGraphics.h>
#include <stdio.h>
#include <stdlib.h>
int main(int argc, char **argv) {
  CFArrayRef list = CGWindowListCopyWindowInfo(kCGWindowListOptionAll | kCGWindowListExcludeDesktopElements, kCGNullWindowID);
  if (!list) return 1;
  long best = -1; double area = 0;
  for (CFIndex i = 0; i < CFArrayGetCount(list); i++) {
    CFDictionaryRef w = CFArrayGetValueAtIndex(list, i);
    int pid = 0, layer = 0; long wid = 0;
    CFNumberGetValue(CFDictionaryGetValue(w, kCGWindowOwnerPID), kCFNumberIntType, &pid);
    CFNumberGetValue(CFDictionaryGetValue(w, kCGWindowLayer), kCFNumberIntType, &layer);
    CFNumberGetValue(CFDictionaryGetValue(w, kCGWindowNumber), kCFNumberLongType, &wid);
    int match = 0;
    for (int a = 1; a < argc; a++) if (atoi(argv[a]) == pid) match = 1;
    if (!match || layer != 0) continue;
    CGRect r; CGRectMakeWithDictionaryRepresentation(CFDictionaryGetValue(w, kCGWindowBounds), &r);
    if (r.size.width * r.size.height > area) { area = r.size.width * r.size.height; best = wid; }
  }
  if (best < 0) return 2;
  printf("%ld\n", best);
  return 0;
}
