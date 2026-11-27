#include <stdint.h>
#include <stddef.h>
#include <stdbool.h>
typedef struct { uint32_t x, y, width, height; } PixelRect;
PixelRect snap_selection(uint32_t, uint32_t, double, double, double, double);
bool snap_crop(const uint8_t *, size_t, size_t, uint32_t, uint32_t, PixelRect, uint8_t *, size_t);

#include <libproc.h>
#include <sys/resource.h>
static inline int64_t process_footprint(pid_t pid) {
    struct rusage_info_v2 usage;
    if (proc_pid_rusage(pid, RUSAGE_INFO_V2, (rusage_info_t *)&usage) != 0) return -1;
    return (int64_t)usage.ri_phys_footprint;
}
