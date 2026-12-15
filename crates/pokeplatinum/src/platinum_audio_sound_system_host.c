/* Host-side adaptation for the two SoundSystem entry points called by NitroMain.
 * It deliberately does not claim to implement the NitroSystem/NNS sound driver.
 * The runtime binding and detailed status live in Arkeon's Rust engine.
 */
#include <stdint.h>

/* Match only the pointer tags from the upstream SoundSystem_Init prototype.
 * These incomplete declarations avoid importing NitroSystem layout types. */
typedef struct ChatotCry ChatotCry;
typedef struct Options Options;

extern int32_t arkeon_platinum_audio_sound_system_init(void);
extern int32_t arkeon_platinum_audio_sound_system_tick(void);

/* The current host backend does not provide microphone/Chatot capture or the
 * original Options-dependent hardware sound mode. These inputs are preserved
 * by the ABI and explicitly ignored by this limited host adapter. */
void SoundSystem_Init(ChatotCry *chatot_cry, Options *options)
{
    (void)chatot_cry;
    (void)options;
    (void)arkeon_platinum_audio_sound_system_init();
}

/* Advances the bound host control service. PCM submission is driven separately
 * by the platform VBlank audio callback; this is not NNS_SndMain. */
void SoundSystem_Tick(void)
{
    (void)arkeon_platinum_audio_sound_system_tick();
}
