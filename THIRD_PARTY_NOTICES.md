# Third-party notices

Frost contains no code or assets of Minecraft. Libraries are downloaded when Frost is built, each under its own licence:
[docs/native/THIRD_PARTY.md](docs/native/THIRD_PARTY.md). The fonts Chakra Petch and IBM Plex Sans are under the SIL Open Font License 1.1,
texts in [engine/client/fonts](engine/client/fonts). `gradle/wrapper/gradle-wrapper.jar` is part of Gradle, Apache License 2.0.

Two parts of `engine/server` follow code of these projects closely:

- [deepslate](https://github.com/misode/deepslate), for `src/land/aquifer.rs`, Copyright (c) 2021 Misode
- [cubiomes](https://github.com/Cubitect/cubiomes), for `Borders` in `src/land/biome.rs`, Copyright (c) 2020 Cubitect

Both are under this licence:

> MIT License
>
> Permission is hereby granted, free of charge, to any person obtaining a copy
> of this software and associated documentation files (the "Software"), to deal
> in the Software without restriction, including without limitation the rights
> to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
> copies of the Software, and to permit persons to whom the Software is
> furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all
> copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
> IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
> FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
> AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
> LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
> OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
> SOFTWARE.
