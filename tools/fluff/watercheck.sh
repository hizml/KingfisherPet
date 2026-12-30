#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")"
tmp="$(mktemp -d)"
cat > "$tmp/check.cpp" <<'CPP'
#define main renderMain
#include "film.cpp"
#undef main
int main(){
 float hi=-100, edge=-100;
 for(int i=0;i<=3650;i++){
  timeS=.001f*i;
  float y=fishY(), d=pondEdge(fishX(),fishZ());
  if(!(y<0 && d<0)){fprintf(stderr,"outside at %d ms, y=%g edge=%g\n",i,y,d);return 1;}
  hi=max(hi,y);edge=max(edge,d);
 }
 printf("3651 samples: fish center always submerged and inside pond. Max height %.4f, max edge %.4f\n",hi,edge);
 return 0;
}
CPP
clang++ -std=c++17 -O2 -Wno-return-type -I. -I/opt/homebrew/include -L/opt/homebrew/lib "$tmp/check.cpp" -lpng -o "$tmp/test"
"$tmp/test"
