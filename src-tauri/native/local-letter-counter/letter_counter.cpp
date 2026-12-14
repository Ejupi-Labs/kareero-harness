#include "letter_counter.h"

#include "log.h"
#include "server-common.h"
#include <nlohmann/json.hpp>

#include <array>
#include <cstdio>
#include <fcntl.h>
#include <limits>
#include <memory>
#include <mutex>
#include <set>
#include <stdexcept>
#include <string>
#include <string_view>
#include <sys/stat.h>
#include <unistd.h>

namespace {

constexpr size_t request_limit = 24 * 1024;
constexpr size_t template_limit = 24 * 1024;
constexpr size_t json_depth_limit = 16;

using Model = std::unique_ptr<llama_model, decltype(&llama_model_free)>;
using ModelFile = std::unique_ptr<FILE, decltype(&std::fclose)>;
using Envelope = nlohmann::json;

std::mutex counter_lane;
std::once_flag log_policy;

void discard_log(enum ggml_log_level, const char *, void *) noexcept {}

void silence_embedded_logs() {
    // These are the embedded vocabulary-only upstream libraries. Set their log
    // policy before any template can see applicant input.
    common_log_set_verbosity_thold(-1);
    llama_log_set(discard_log, nullptr);
    ggml_log_set(discard_log, nullptr);
}

bool same_file(const struct stat & left, const struct stat & right) {
    return S_ISREG(right.st_mode) && left.st_dev == right.st_dev && left.st_ino == right.st_ino
        && left.st_size == right.st_size && left.st_mtim.tv_sec == right.st_mtim.tv_sec
        && left.st_mtim.tv_nsec == right.st_mtim.tv_nsec && left.st_ctim.tv_sec == right.st_ctim.tv_sec
        && left.st_ctim.tv_nsec == right.st_ctim.tv_nsec;
}

bool valid_response_format(const Envelope & value) {
    // This is the v1 response format emitted by FrozenLetterRequest. A fixed
    // schema excludes request-supplied grammars and recursive or remote refs.
    static const Envelope format = Envelope::parse(R"({
        "type": "json_schema", "json_schema": {
            "name": "local_vacancy_letter", "strict": true, "schema": {
                "type": "object", "additionalProperties": false,
                "required": ["locale", "units"], "properties": {
                    "locale": {"const": ""}, "units": {
                        "type": "array", "minItems": 3, "maxItems": 8, "items": {
                            "type": "object", "additionalProperties": false,
                            "required": ["role", "text", "sourceLabels", "literalQuotes"],
                            "properties": {
                                "role": {"enum": ["opening", "development", "closing"]},
                                "text": {"type": "string", "minLength": 1},
                                "sourceLabels": {"type": "array", "items": {"type": "string"}},
                                "literalQuotes": {"type": "array", "items": {"type": "string"}}
                            }
                        }
                    }
                }
            }
        }
    })");
    auto expected = format;
    const auto & locale = value.at("json_schema").at("schema").at("properties").at("locale").at("const");
    if (!locale.is_string() || locale.get_ref<const std::string &>().empty()) {
        return false;
    }
    expected["json_schema"]["schema"]["properties"]["locale"]["const"] = locale;
    return expected == value;
}

Envelope read_envelope(const uint8_t * request, size_t request_size) {
    std::array<std::set<std::string>, json_depth_limit + 1> keys;
    return Envelope::parse(request, request + request_size, [&](int depth, Envelope::parse_event_t event, Envelope & value) {
        if (depth < 0 || static_cast<size_t>(depth) >= json_depth_limit) {
            throw std::invalid_argument("request nesting");
        }
        if (event == Envelope::parse_event_t::object_start) {
            keys[depth + 1].clear();
        } else if (event == Envelope::parse_event_t::key && !keys[depth].insert(value.get<std::string>()).second) {
            throw std::invalid_argument("duplicate request key");
        }
        return true;
    });
}

bool text_message(const Envelope & message, const char * role) {
    return message.is_object() && message.size() == 2 && message.at("role") == role
        && message.at("content").is_string();
}

bool reviewed_envelope(const Envelope & body, const std::string & model_label) {
    if (!body.is_object() || body.size() != 7 || body.at("model") != model_label
        || !body.at("max_tokens").is_number_integer() || body.at("max_tokens") != 512
        || !body.at("n").is_number_integer() || body.at("n") != 1
        || !body.at("temperature").is_number_integer() || body.at("temperature") != 0
        || body.at("stream") != false) {
        return false;
    }
    const auto & messages = body.at("messages");
    return messages.is_array() && messages.size() == 2 && text_message(messages.at(0), "system")
        && text_message(messages.at(1), "user") && valid_response_format(body.at("response_format"));
}

std::string copy_text(const uint8_t * bytes, size_t size) {
    return std::string(reinterpret_cast<const char *>(bytes), size);
}

} // namespace

struct kareero_letter_vocabulary_v1 {
    ModelFile file;
    struct stat identity;
    Model model;
    server_chat_params params;
    std::string label;

    bool unchanged() const {
        struct stat current {};
        return fstat(fileno(file.get()), &current) == 0 && same_file(identity, current);
    }
};

uint32_t kareero_letter_vocabulary_open_v1(
    int model_fd, const uint8_t * template_bytes, size_t template_size,
    const uint8_t * model_label, size_t model_label_size,
    kareero_letter_vocabulary_v1 ** out_vocabulary) noexcept {
    if (!out_vocabulary) {
        return KAREERO_LETTER_COUNT_UNAVAILABLE;
    }
    *out_vocabulary = nullptr;
    if (!template_bytes || template_size == 0 || template_size > template_limit
        || !model_label || model_label_size == 0 || model_label_size > request_limit) {
        return KAREERO_LETTER_COUNT_UNAVAILABLE;
    }
    try {
        const std::unique_lock<std::mutex> lane(counter_lane, std::try_to_lock);
        if (!lane.owns_lock()) {
            return KAREERO_LETTER_COUNT_UNAVAILABLE;
        }
        struct stat original {}, opened {};
        const int flags = fcntl(model_fd, F_GETFL);
        if (flags == -1 || (flags & O_ACCMODE) != O_RDONLY || fstat(model_fd, &original) != 0
            || !S_ISREG(original.st_mode) || original.st_size <= 0) {
            return KAREERO_LETTER_COUNT_UNAVAILABLE;
        }
        // Reopen the held descriptor, with an independent offset and no lookup
        // of the model's pathname. The model loader reads only its vocabulary.
        const auto descriptor = "/proc/self/fd/" + std::to_string(model_fd);
        ModelFile file(std::fopen(descriptor.c_str(), "rbe"), std::fclose);
        if (!file || fstat(fileno(file.get()), &opened) != 0 || !same_file(original, opened)) {
            return KAREERO_LETTER_COUNT_UNAVAILABLE;
        }

        std::call_once(log_policy, silence_embedded_logs);
        auto load = llama_model_default_params();
        ggml_backend_dev_t no_devices[] = {nullptr};
        load.devices = no_devices;
        load.split_mode = LLAMA_SPLIT_MODE_NONE;
        load.load_mode = LLAMA_LOAD_MODE_NONE;
        load.vocab_only = true;
        // The pinned loader supports vocabulary-only reads without backend
        // initialization, which would otherwise discover dynamic backends.
        Model model(llama_model_load_from_file_ptr(file.get(), load), llama_model_free);
        if (!model || !llama_model_get_vocab(model.get())) {
            return KAREERO_LETTER_COUNT_UNAVAILABLE;
        }
        const auto expected_template = std::string_view(reinterpret_cast<const char *>(template_bytes), template_size);
        const char * embedded_template = llama_model_chat_template(model.get(), nullptr);
        if (!embedded_template || expected_template != embedded_template) {
            return KAREERO_LETTER_COUNT_UNAVAILABLE;
        }
        auto templates = common_chat_templates_init(model.get(), "");
        if (!templates || common_chat_templates_source(templates.get()) != expected_template) {
            return KAREERO_LETTER_COUNT_UNAVAILABLE;
        }

        server_chat_params params{};
        params.use_jinja = true;
        params.prefill_assistant = true;
        params.reasoning_format = COMMON_REASONING_FORMAT_DEEPSEEK;
        params.chat_template_kwargs = {{"enable_thinking", "false"}, {"preserve_reasoning", "true"}};
        params.tmpls = std::move(templates);
        params.enable_thinking = false;
        params.reasoning_budget = 0;

        auto vocabulary = std::make_unique<kareero_letter_vocabulary_v1>(kareero_letter_vocabulary_v1{
            std::move(file), original, std::move(model), std::move(params), copy_text(model_label, model_label_size),
        });
        if (!vocabulary->unchanged()) {
            return KAREERO_LETTER_COUNT_UNAVAILABLE;
        }
        *out_vocabulary = vocabulary.release();
        return KAREERO_LETTER_COUNT_OK;
    } catch (...) {
        return KAREERO_LETTER_COUNT_UNAVAILABLE;
    }
}

uint32_t kareero_letter_count_v1(
    const kareero_letter_vocabulary_v1 * vocabulary,
    const uint8_t * request, size_t request_size, uint32_t * out_tokens) noexcept {
    if (!out_tokens) {
        return KAREERO_LETTER_COUNT_UNAVAILABLE;
    }
    *out_tokens = 0;
    if (!request || request_size == 0 || request_size > request_limit) {
        return KAREERO_LETTER_COUNT_INVALID_REQUEST;
    }
    try {
        const std::unique_lock<std::mutex> lane(counter_lane, std::try_to_lock);
        if (!lane.owns_lock() || !vocabulary || !vocabulary->unchanged()) {
            return KAREERO_LETTER_COUNT_UNAVAILABLE;
        }
        try {
            const auto body = read_envelope(request, request_size);
            if (!reviewed_envelope(body, vocabulary->label)) {
                return KAREERO_LETTER_COUNT_INVALID_REQUEST;
            }
        } catch (const Envelope::exception &) {
            return KAREERO_LETTER_COUNT_INVALID_REQUEST;
        } catch (const std::invalid_argument &) {
            return KAREERO_LETTER_COUNT_INVALID_REQUEST;
        }

        auto body = json::parse(copy_text(request, request_size));
        const auto * vocab = llama_model_get_vocab(vocabulary->model.get());
        std::vector<raw_buffer> files;
        common_chat_session session;
        const auto parsed = oaicompat_chat_params_parse(vocab, body, vocabulary->params, files, session);
        const auto & prompt = parsed.at("prompt");
        if (!files.empty() || !prompt.is_string()) {
            return KAREERO_LETTER_COUNT_UNAVAILABLE;
        }
        const auto tokens = tokenize_mixed(vocab, prompt, true, true).size();
        if (tokens == 0 || tokens > std::numeric_limits<uint32_t>::max() || !vocabulary->unchanged()) {
            return KAREERO_LETTER_COUNT_UNAVAILABLE;
        }
        *out_tokens = static_cast<uint32_t>(tokens);
        return KAREERO_LETTER_COUNT_OK;
    } catch (...) {
        return KAREERO_LETTER_COUNT_UNAVAILABLE;
    }
}

void kareero_letter_vocabulary_close_v1(kareero_letter_vocabulary_v1 * vocabulary) noexcept {
    delete vocabulary;
}
