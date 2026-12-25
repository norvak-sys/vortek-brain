// AI03C. Private stdin/stdout only. ABI pinned to ggml-org/llama.cpp b13331.
#define NOMINMAX
#include <windows.h>
#include "llama.h"
#include <vector>
#include <cstdio>
#include <cstdlib>
#include <fcntl.h>
#include <io.h>
#include <algorithm>
#include <chrono>
using Clock = std::chrono::steady_clock;
#define API(module,fn) auto fn = reinterpret_cast<decltype(&::fn)>(GetProcAddress(module,#fn)); if(!fn) return 3

int main(int argc, char **argv) {
    if (argc != 4) return 1;
    int threads=atoi(argv[1]), ctx=atoi(argv[2]), limit=atoi(argv[3]);
    if (threads<1 || threads>12 || ctx<2048 || ctx>8192 || limit<8 || limit>512) return 1;
    _setmode(_fileno(stdin), _O_BINARY);
    SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_APPLICATION_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32);
    auto g=LoadLibraryW(L"ggml.dll"), l=LoadLibraryW(L"llama.dll");
    if (!g || !l) return 2;
    API(g,ggml_backend_load);
    API(l,llama_backend_init);
    API(l,llama_backend_free);
    API(l,llama_model_default_params);
    API(l,llama_context_default_params);
    API(l,llama_model_load_from_file);
    API(l,llama_model_free);
    API(l,llama_model_get_vocab);
    API(l,llama_init_from_model);
    API(l,llama_free);
    API(l,llama_tokenize);
    API(l,llama_token_to_piece);
    API(l,llama_batch_get_one);
    API(l,llama_decode);
    API(l,llama_sampler_init_greedy);
    API(l,llama_sampler_sample);
    API(l,llama_sampler_free);
    API(l,llama_vocab_is_eog);
    if (!ggml_backend_load(".\\ggml-cpu-alderlake.dll")) return 4;
    llama_backend_init();
    auto mp=llama_model_default_params();
    mp.n_gpu_layers=0;
    mp.load_mode=LLAMA_LOAD_MODE_MMAP;
    auto start=Clock::now();
    auto model=llama_model_load_from_file("../Qwen3.5-4B-Q4_K_M.gguf",mp);
    if (!model) return 5;
    printf("L %lld\n",std::chrono::duration_cast<std::chrono::microseconds>(Clock::now()-start).count());
    fflush(stdout);
    auto vocab=llama_model_get_vocab(model);
    auto cp=llama_context_default_params();
    cp.n_ctx=ctx;
    cp.n_threads=cp.n_threads_batch=threads;
    cp.n_batch=cp.n_ubatch=256;
    cp.offload_kqv=false;
    // Hybrid recurrent state can only be extended, never cut back to a partial match.
    llama_context * c=nullptr;
    std::vector<llama_token> cached;
    uint32_t len;
    while (fread(&len,4,1,stdin)==1) {
        if (!len || len>65536) return 6;
        std::vector<char> input(len);
        if (fread(input.data(),1,len,stdin)!=len) return 6;
        std::vector<llama_token> ids(ctx);
        int n=llama_tokenize(vocab,input.data(),len,ids.data(),ctx,false,true);
        if (n<1 || n+limit>ctx) { puts("C"); fflush(stdout); continue; }
        int reuse=0;
        if(c && !cached.empty() && cached.size()<static_cast<size_t>(n)
           && std::equal(cached.begin(),cached.end(),ids.begin())) {
            reuse=static_cast<int>(cached.size());
        } else {
            if(c) llama_free(c);
            c=llama_init_from_model(model,cp);
        }
        printf("P %d %d\n",reuse,n); fflush(stdout);
        cached.assign(ids.begin(),ids.begin()+n);
        if(!c) return 7;
        for(int i=reuse;i<n;i+=256)
            if(llama_decode(c,llama_batch_get_one(ids.data()+i,std::min(256,n-i)))) return 8;
        auto sampler=llama_sampler_init_greedy();
        int i=0;
        for(;i<limit;++i) {
            auto id=llama_sampler_sample(sampler,c,-1);
            if(llama_vocab_is_eog(vocab,id)) break;
            cached.push_back(id);
            char piece[1024];
            int size=llama_token_to_piece(vocab,id,piece,sizeof piece,0,false);
            if(size<0) return 9;
            putchar('T');
            for(int j=0;j<size;++j) printf("%02x",(unsigned char)piece[j]);
            putchar('\n'); fflush(stdout);
            if(i+1<limit && llama_decode(c,llama_batch_get_one(&id,1))) return 8;
        }
        llama_sampler_free(sampler);
        if(i==limit) cached.clear();
        puts(i==limit?"LIMIT":"DONE"); fflush(stdout);
    }
    if(c) llama_free(c);
    llama_model_free(model);
    llama_backend_free();
}


