#pragma once

#if defined(_WIN32) && defined(__has_include)
#if __has_include(<sdkddkver.h>)
#include <sdkddkver.h>
#if defined(WDK_NTDDI_VERSION) && defined(NTDDI_WIN10_RS3) && (WDK_NTDDI_VERSION <= NTDDI_WIN10_RS3)
#if __has_include(<afunix.h>)
struct sockaddr_un {
    unsigned short sun_family;
    char sun_path[108];
};
#endif
#endif
#endif
#endif
