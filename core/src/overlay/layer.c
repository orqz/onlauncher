/* The Vulkan layer a game loads when onlauncher shows its overlay in it.
 *
 * Stores such as Steam start games themselves, so MangoHud can't be handed its
 * settings the usual way, through the environment. This layer sets them from
 * inside the game and then steps aside: MangoHud answers all Vulkan calls. */
#include <dlfcn.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

#define DECLINED -3 /* VK_ERROR_INITIALIZATION_FAILED: the game goes on without the layer. */

typedef int (*negotiate_fn)(void *);

/* Where distributions put MangoHud. Steam's container has the system under /run/host. */
#if __SIZEOF_POINTER__ == 8
static const char *const places[] = {
    "/usr/lib/mangohud/libMangoHud.so",
    "/usr/lib64/mangohud/libMangoHud.so",
    "/usr/lib/x86_64-linux-gnu/mangohud/libMangoHud.so",
    "/run/host/usr/lib/mangohud/libMangoHud.so",
    "/run/host/usr/lib64/mangohud/libMangoHud.so",
    "/run/host/usr/lib/x86_64-linux-gnu/mangohud/libMangoHud.so",
};
#else
static const char *const places[] = {
    "/usr/lib32/mangohud/libMangoHud.so",
    "/usr/lib/mangohud/libMangoHud.so",
    "/usr/lib/i386-linux-gnu/mangohud/libMangoHud.so",
    "/run/host/usr/lib32/mangohud/libMangoHud.so",
    "/run/host/usr/lib/mangohud/libMangoHud.so",
    "/run/host/usr/lib/i386-linux-gnu/mangohud/libMangoHud.so",
};
#endif

__attribute__((visibility("default")))
int vkNegotiateLoaderLayerInterfaceVersion(void *interface)
{
    const char *home = getenv("HOME");
    char settings[4096];
    int length = snprintf(settings, sizeof settings, "%s/.onlauncher/overlay/hud.conf", home ? home : "");
    if (length >= (int)sizeof settings || access(settings, R_OK) != 0)
        return DECLINED;

    for (size_t i = 0; i < sizeof places / sizeof *places; i++) {
        void *hud = dlopen(places[i], RTLD_NOW | RTLD_LOCAL);
        negotiate_fn negotiate = hud ? (negotiate_fn)dlsym(hud, "vkNegotiateLoaderLayerInterfaceVersion") : NULL;
        if (negotiate) {
            setenv("MANGOHUD_CONFIGFILE", settings, 1);
            return negotiate(interface);
        }
    }
    return DECLINED;
}
