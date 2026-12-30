set -e
clang++ -std=c++17 -O3 -ffast-math -mcpu=native -I/opt/homebrew/include -L/opt/homebrew/lib film.cpp -lpng -o film
