CXX ?= g++
CXXFLAGS ?= -O2 -std=c++17 -Wall -Wextra -pedantic
LDLIBS ?= -lgl2ps -lGL

.PHONY: all scene pdf svg clean
all: render

render: render.cpp
	$(CXX) $(CXXFLAGS) $< -o $@ $(LDLIBS)

scene:
	wolframscript -file export.wls scene.txt

pdf: render scene
	./render scene.txt output.pdf

svg: render scene
	./render scene.txt output.svg

clean:
	rm -f render scene.txt output.pdf output.svg rotated.pdf
