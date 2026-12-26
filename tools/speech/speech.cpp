// rustcut-speech writes down what is said. rustcut starts it like ffmpeg and hands it sound, src/speech/engine.rs is the
// other side. It is a thin layer around whisper.cpp, which has the models of Whisper and of Parakeet.
//
//   rustcut-speech MODEL LANGUAGE THREADS [no-gpu]  < sound
//
// LANGUAGE is a code like "ru" or "auto". The sound is mono, 16000 samples a second, 32 bit floating point, without a header. What
// comes out, a line each, times in thousandths of a second:
//
//   on NAME                   where it runs: a graphics card, or CPU
//   language ru 0.98          what was found out, for "auto" and Whisper only
//   piece FROM TO SILENT      a sentence or so, and how likely nobody says anything there, 0 to 1
//   token FROM TO P TEXT      a part of a word, or a sign. A new word begins with a space. It may be half of a letter
//   at TIME                   everything before it is finished
//   end
//
// Only what sounds like speech gets to the model: where nobody speaks these models make up text. A small model that is built in
// (Silero) finds it. For Whisper several pieces of
// speech go in together, up to half a minute, because it takes as long for one word as for thirty seconds. Parakeet gets each
// alone: it jumps over whole sentences when the voice changes, so wherever somebody spoke and no word came it listens again.
//
// SPDX-License-Identifier: GPL-3.0-only
#include "ggml-backend.h"
#include "parakeet.h"
#include "voice.h" // the bytes of that model, tools/speech.sh writes it
#include "whisper.h"
#include <algorithm>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <memory>
#include <string>
#include <vector>
#ifdef _WIN32
#include <fcntl.h>
#include <io.h>
#endif

static const int RATE = 16000;
static const int WINDOW = 512;          // the voice model looks at so many samples at a time
static const int AROUND = RATE * 2 / 5; // kept before and after speech, and a pause twice as long parts two pieces
static const int MOST = RATE * 28;      // Whisper hears thirty seconds at once
static const float SPEAKS = 0.5f, SILENT = 0.35f;

[[noreturn]] static void fail(const char * what) {
    fprintf(stderr, "%s\n", what);
    exit(1);
}
static void quiet(ggml_log_level level, const char * text, void *) {
    if (level == GGML_LOG_LEVEL_ERROR) fputs(text, stderr);
}

// Files are opened here, whisper.cpp only knows the names Windows had in 1995.
template <class L> static L loader(FILE * f) {
    L l = {};
    l.context = f;
    l.read = [](void * f, void * to, size_t n) { return fread(to, 1, n, (FILE *) f); };
    l.eof = [](void * f) { return feof((FILE *) f) != 0; };
    l.close = [](void * f) { fclose((FILE *) f); };
    return l;
}

// the model for voices, out of memory
static size_t voice_at = 0;
static whisper_model_loader voice_loader() {
    whisper_model_loader l = {};
    l.read = [](void *, void * to, size_t n) {
        n = std::min(n, sizeof(VOICE) - voice_at);
        memcpy(to, VOICE + voice_at, n);
        voice_at += n;
        return n;
    };
    l.eof = [](void *) { return voice_at >= sizeof(VOICE); };
    l.close = [](void *) {};
    return l;
}

// a part of the sound, and where it lies in what the model gets
struct Part {
    int64_t from;
    int n, at;
};

struct Speech {
    whisper_context * whisper = nullptr;
    parakeet_context * parakeet = nullptr;
    whisper_vad_context * voice = nullptr;
    int threads = 4;
    std::string language;
    bool find = false; // the language

    // what was read and may still be needed, sound[0] is sample number `base`. chances[i] is about window i of it
    std::vector<float> sound, chances;
    int64_t base = 0;
    // the speech that goes on: windows from the first to the last with a voice, -1 when nobody speaks
    int first = -1, last = -1;
    // finished pieces that wait for more, the model gets them together
    std::vector<Part> parts;
    std::vector<float> packed;
    int64_t taken = 0; // up to here

    static long ms(int64_t samples) { return (long) (samples * 1000 / RATE); }

    // a time in what the model got, in hundredths of a second, as one on the timeline
    void times(int64_t a, int64_t b, long & from, long & to) const {
        const int at = (int) std::clamp<int64_t>(a * (RATE / 100), 0, (int64_t) packed.size() - 1);
        const Part * p = &parts[0];
        for (const Part & q : parts) if (q.at <= at) p = &q;
        from = ms(p->from + at - p->at);
        to = ms(p->from + std::clamp<int64_t>(b * (RATE / 100) - p->at, at - p->at, p->n));
    }
    void token(int64_t a, int64_t b, float p, std::string text) const {
        long from, to;
        times(a, b, from, to);
        std::replace(text.begin(), text.end(), '\n', ' ');
        printf("token %ld %ld %.3f %s\n", from, to, p, text.c_str());
    }
    void piece(int64_t a, int64_t b, float silent) const {
        long from, to, x;
        times(a, a, from, x);
        times(b, b, x, to);
        printf("piece %ld %ld %.3f\n", from, std::max(from, x), silent);
    }

    void find_language() {
        if (whisper_pcm_to_mel(whisper, packed.data(), (int) packed.size(), threads) != 0) fail("the sound can not be looked at");
        std::vector<float> chance(whisper_lang_max_id() + 1);
        const int id = whisper_lang_auto_detect(whisper, 0, threads, chance.data());
        if (id < 0) fail("the language can not be found");
        language = whisper_lang_str(id);
        printf("language %s %.3f\n", language.c_str(), chance[id]);
    }

    float hear_whisper() {
        whisper_full_params w = whisper_full_default_params(WHISPER_SAMPLING_BEAM_SEARCH);
        w.n_threads = threads;
        w.language = language.c_str();
        w.no_context = true; // or one that repeats itself goes on doing so
        w.token_timestamps = true;
        w.suppress_nst = true;
        w.print_progress = w.print_timestamps = w.print_realtime = false;
        if (whisper_full(whisper, w, packed.data(), (int) packed.size()) != 0) fail("the model failed");
        float sum = 0, count = 0;
        for (int i = 0; i < whisper_full_n_segments(whisper); i++)
            for (int k = 0; k < whisper_full_n_tokens(whisper, i); k++)
                if (whisper_full_get_token_id(whisper, i, k) < whisper_token_eot(whisper)) sum += whisper_full_get_token_p(whisper, i, k), count++;
        return count > 0 ? sum / count : 0;
    }
    void tell_whisper() const {
        for (int i = 0; i < whisper_full_n_segments(whisper); i++) {
            piece(whisper_full_get_segment_t0(whisper, i), whisper_full_get_segment_t1(whisper, i), whisper_full_get_segment_no_speech_prob(whisper, i));
            std::vector<whisper_token_data> all;
            for (int k = 0; k < whisper_full_n_tokens(whisper, i); k++) {
                const whisper_token_data t = whisper_full_get_token_data(whisper, i, k);
                if (t.id < whisper_token_eot(whisper)) all.push_back(t);
            }
            for (size_t k = 0; k < all.size(); k++) {
                // Where the model looked when it wrote this one is much closer than its own guess, and a tenth of a second late
                const auto at = [](const whisper_token_data & t) { return t.t_dtw >= 0 ? std::max<int64_t>(t.t_dtw - 10, 0) : t.t0; };
                const int64_t from = at(all[k]), next = k + 1 < all.size() ? at(all[k + 1]) : from + 40;
                token(from, std::clamp<int64_t>(next, from, from + 60), all[k].p, whisper_token_to_str(whisper, all[k].id));
            }
        }
    }
    struct Token {
        int64_t from, to; // hundredths of a second
        float p;
        std::string text;
    };
    std::vector<Token> read_parakeet(int64_t from, int64_t to) const {
        const int64_t a = std::clamp<int64_t>(from * (RATE / 100), 0, (int64_t) packed.size());
        const int64_t b = std::clamp<int64_t>(to * (RATE / 100), a, (int64_t) packed.size());
        parakeet_full_params w = parakeet_full_default_params(PARAKEET_SAMPLING_GREEDY);
        w.n_threads = threads;
        w.no_context = true;
        if (parakeet_full(parakeet, w, packed.data() + a, (int) (b - a)) != 0) fail("the model failed");
        std::vector<Token> out;
        for (int i = 0; i < parakeet_full_n_segments(parakeet); i++)
            for (int k = 0; k < parakeet_full_n_tokens(parakeet, i); k++) {
                const parakeet_token_data t = parakeet_full_get_token_data(parakeet, i, k);
                // a space is written as a mark of its own in there
                std::string text = parakeet_token_to_str(parakeet, t.id);
                for (size_t at; (at = text.find("\xe2\x96\x81")) != std::string::npos;) text.replace(at, 3, " ");
                out.push_back({ from + t.t0, from + t.t1, t.p, text });
            }
        return out;
    }
    // how long somebody speaks between two times of what the model got, in hundredths of a second
    int spoken(int64_t from, int64_t to) const {
        const int64_t a = (parts[0].from + from * (RATE / 100) - base) / WINDOW, b = (parts[0].from + to * (RATE / 100) - base) / WINDOW;
        int n = 0;
        for (int64_t i = std::max<int64_t>(a, 0); i < std::min<int64_t>(b, (int64_t) chances.size()); i++) n += chances[i] >= SPEAKS;
        return n * WINDOW * 100 / RATE;
    }
    void hear_parakeet() const {
        const int64_t all = (int64_t) packed.size() * 100 / RATE;
        const std::vector<Token> first_look = read_parakeet(0, all);
        std::vector<Token> tokens;
        int64_t before = 0;
        for (size_t i = 0; i <= first_look.size(); i++) {
            const int64_t next = i < first_look.size() ? first_look[i].from : all;
            // a word may be longer than it is said to be, so what is missing has to be more than one
            if (!first_look.empty() && spoken(before, next) > 120)
                for (const Token & t : read_parakeet(before, next)) tokens.push_back(t);
            if (i == first_look.size()) break;
            tokens.push_back(first_look[i]);
            before = std::max(before, first_look[i].to);
        }
        if (tokens.empty()) return;
        piece(tokens.front().from, tokens.back().to, 0);
        for (const Token & t : tokens) token(t.from, t.to, t.p, t.text);
    }

    // hand over what waits
    void hear() {
        if (parts.empty()) return;
        if (parakeet) {
            hear_parakeet();
        } else {
            const bool first_time = language.empty();
            if (first_time) find_language();
            // somebody speaks another language now, perhaps
            if (hear_whisper() < 0.5f && find && !first_time) {
                const std::string before = language;
                find_language();
                if (language != before) hear_whisper();
            }
            tell_whisper();
        }
        parts.clear();
        packed.clear();
        fflush(stdout);
    }

    // these samples are speech
    void take(int64_t from, int64_t to) {
        from = std::max({ from, base, taken });
        to = std::min<int64_t>(to, base + (int64_t) sound.size());
        if (to <= from) return;
        taken = to;
        if (packed.size() + (size_t) (to - from) > (size_t) MOST + 2 * AROUND) hear();
        parts.push_back({ from, (int) (to - from), (int) packed.size() });
        packed.insert(packed.end(), sound.begin() + (from - base), sound.begin() + (to - base));
        if (parakeet) hear();
    }

    // look at the windows from here on, `over` when no more sound will come
    void look(size_t from, bool over) {
        const int gap = 2 * AROUND / WINDOW;
        for (int i = (int) from; i < (int) chances.size(); i++) {
            if (chances[i] >= SPEAKS || (first >= 0 && i == last + 1 && chances[i] >= SILENT)) {
                if (first < 0) first = i;
                last = i;
            }
            if (first < 0) continue;
            if (i - last >= gap) {
                close(last + 1);
                first = last = -1;
            } else if ((i - first) * WINDOW >= MOST) {
                // nobody holds their breath for so long: cut in the longest pause of the second half
                int best = i, length = 0;
                float least = 2;
                for (int k = first + (i - first) / 2, run = 0; k <= i; k++) {
                    run = chances[k] < SILENT ? run + 1 : 0;
                    if (run > length) length = run, best = k - run / 2;
                    if (length == 0 && chances[k] < least) least = chances[k], best = k;
                }
                take(base + (int64_t) first * WINDOW - AROUND, base + (int64_t) best * WINDOW);
                first = best;
                last = std::max(last, first);
            }
        }
        if (over && first >= 0) close(last + 1);
    }
    void close(int end) {
        // a click of the tongue is no word
        int voice = 0;
        for (int k = first; k < end; k++) voice += chances[k] >= SPEAKS;
        if (voice >= 5) take(base + (int64_t) first * WINDOW - AROUND, base + (int64_t) end * WINDOW + AROUND);
    }

    void run() {
        std::vector<float> in(WINDOW * 64);
        for (bool over = false; !over;) {
            size_t n = 0, got;
            while (n < in.size() && (got = fread(in.data() + n, sizeof(float), in.size() - n, stdin)) > 0) n += got;
            over = n < in.size();
            const size_t known = chances.size();
            if (n > 0) {
                std::fill(in.begin() + n, in.end(), 0.0f);
                if (!whisper_vad_detect_speech_no_reset(voice, in.data(), (int) in.size())) fail("the model for voices failed");
                sound.insert(sound.end(), in.begin(), in.end());
                chances.insert(chances.end(), whisper_vad_probs(voice), whisper_vad_probs(voice) + whisper_vad_n_probs(voice));
            }
            look(known, over);
            if (over) hear();
            // what comes next may begin a little before the end of what is here
            const int64_t keep = std::max<int64_t>(0, first >= 0 ? (int64_t) first * WINDOW - AROUND : (int64_t) sound.size() - 2 * AROUND);
            const int gone = (int) (keep / WINDOW);
            const int64_t here = base + (first >= 0 ? (int64_t) first * WINDOW : (int64_t) sound.size());
            sound.erase(sound.begin(), sound.begin() + (int64_t) gone * WINDOW);
            chances.erase(chances.begin(), chances.begin() + gone);
            base += (int64_t) gone * WINDOW;
            if (first >= 0) first -= gone, last -= gone;
            printf("at %ld\n", ms(parts.empty() ? here : parts[0].from));
            fflush(stdout);
        }
        puts("end");
    }
};

static int start(int n, char ** args, FILE * model) {
    if (n < 4 || !model) fail("rustcut-speech MODEL LANGUAGE THREADS [no-gpu], and the sound as input");
    const bool gpu = n < 5;
    whisper_log_set(quiet, nullptr);
    parakeet_log_set(quiet, nullptr);
    ggml_backend_load_all();
    const char * on = "CPU";
    for (size_t i = 0; gpu && i < ggml_backend_dev_count(); i++) {
        ggml_backend_dev_t d = ggml_backend_dev_get(i);
        const auto type = ggml_backend_dev_type(d);
        if (type != GGML_BACKEND_DEVICE_TYPE_GPU && type != GGML_BACKEND_DEVICE_TYPE_IGPU) continue;
        on = ggml_backend_dev_description(d);
        break;
    }
    printf("on %s\n", on);
    fflush(stdout);

    Speech s;
    s.threads = std::max(1, atoi(args[3]));
    s.find = !strcmp(args[2], "auto");
    if (!s.find) s.language = args[2];
    if (strstr(args[1], "parakeet")) {
        parakeet_context_params p = parakeet_context_default_params();
        p.use_gpu = gpu;
        auto l = loader<parakeet_model_loader>(model);
        s.parakeet = parakeet_init_with_params(&l, p);
    } else {
        whisper_context_params p = whisper_context_default_params();
        p.use_gpu = gpu;
        p.flash_attn = false; // or the next one does nothing
        p.dtw_token_timestamps = true;
        p.dtw_aheads_preset = strstr(args[1], "small") ? WHISPER_AHEADS_SMALL : strstr(args[1], "base") ? WHISPER_AHEADS_BASE : WHISPER_AHEADS_LARGE_V3_TURBO;
        auto l = loader<whisper_model_loader>(model);
        s.whisper = whisper_init_with_params(&l, p);
    }
    if (!s.whisper && !s.parakeet) fail("the model can not be read");
    whisper_vad_context_params v = whisper_vad_default_context_params();
    v.n_threads = 1; // it is tiny
    v.use_gpu = false;
    auto l = voice_loader();
    s.voice = whisper_vad_init_with_params(&l, v);
    if (!s.voice) fail("the model for voices can not be read");
    whisper_vad_reset_state(s.voice); // it remembers from block to block, and begins with whatever was in memory
    s.run();
    fflush(stdout);
    _Exit(0); // some drivers of graphics cards crash while they tidy up
}

#ifdef _WIN32
int wmain(int n, wchar_t ** wide) {
    _setmode(_fileno(stdin), _O_BINARY);
    _setmode(_fileno(stdout), _O_BINARY);
    std::vector<std::string> text;
    std::vector<char *> args;
    for (int i = 0; i < n; i++) {
        std::string s;
        for (const wchar_t * c = wide[i]; *c; c++) s += *c < 128 ? (char) *c : '_'; // only names of files have other letters
        text.push_back(s);
    }
    for (auto & t : text) args.push_back(&t[0]);
    return start(n, args.data(), n > 1 ? _wfopen(wide[1], L"rb") : nullptr);
}
#else
int main(int n, char ** args) {
    return start(n, args, n > 1 ? fopen(args[1], "rb") : nullptr);
}
#endif
