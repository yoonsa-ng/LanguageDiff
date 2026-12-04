#!/bin/bash
cd "/f/Claude Code/lolchat"
for k in 0 1 2 3; do
  ( mapfile -t V < <(tr -d '\r' < testset/batch$k.txt); PYTHONIOENCODING=utf-8 OCR_THREADS=4 ../.venv/Scripts/python.exe tools/mine.py "${V[@]}" 2>&1 | grep -v WARN > testset/batch$k.log ) &
done
wait
