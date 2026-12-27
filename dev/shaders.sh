#!/bin/sh
# Compiles the shaders in ui/shaders for all systems. Needs qsb: qt6-shadertools on Arch, qt6-shader-baker on Ubuntu.
set -eu
cd "$(dirname "$0")/../ui/shaders"
PATH=$PATH:/usr/lib/qt6/bin
for shader in *.frag; do
    qsb --glsl "100 es,120,150" --hlsl 50 --msl 12 -o "$shader.qsb" "$shader"
done
