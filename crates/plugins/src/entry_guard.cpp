// A plug-in's entry points can throw a C++ exception: iZotope's loaders do when the
// plug-in they load isn't installed. Thrown through Rust, it ends in std::terminate and
// a crash report. Called from here, it is caught and the load just fails.

extern "C" int deckard_call_entry(bool (*entry)(const void*), const void* arg) {
    try {
        return entry(arg) ? 1 : 0;
    } catch (...) {
        return -1;
    }
}

extern "C" void* deckard_call_factory(void* (*get)()) {
    try {
        return get();
    } catch (...) {
        return nullptr;
    }
}

// For the tests: an entry point that throws.
extern "C" bool deckard_entry_that_throws(const void*) {
    throw 1;
}
