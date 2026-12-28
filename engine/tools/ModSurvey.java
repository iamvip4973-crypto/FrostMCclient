import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.lang.classfile.Annotation;
import java.lang.classfile.AnnotationValue;
import java.lang.classfile.Attributes;
import java.lang.classfile.ClassFile;
import java.lang.classfile.ClassModel;
import java.lang.classfile.constantpool.ClassEntry;
import java.lang.classfile.constantpool.MemberRefEntry;
import java.lang.classfile.constantpool.PoolEntry;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.Set;
import java.util.TreeSet;
import java.util.zip.ZipEntry;
import java.util.zip.ZipInputStream;

/**
 * Counts what a mod jar needs from Minecraft's own Java classes, including jars inside it. Reads
 * only the mod's bytecode; no Minecraft file is needed. Runs on JDK 24 or newer:
 *
 * <pre>java engine/tools/ModSurvey.java mod.jar ...</pre>
 *
 * <p>The numbers are a lower bound for a compatibility layer: reflection, access wideners and what
 * the Minecraft classes need themselves are not counted.
 */
final class ModSurvey {
	private int classes;
	private int classesUsingMinecraft;
	private int subclasses;
	private final Set<String> minecraftClasses = new TreeSet<>();
	private final Set<String> minecraftMembers = new TreeSet<>();
	private int mixins;
	private final Set<String> mixinTargets = new TreeSet<>();
	private int injections;

	public static void main(String[] args) throws IOException {
		System.out.println("| Mod jar | Classes | using Minecraft | extending Minecraft classes "
				+ "| Minecraft classes named | Minecraft members used | Mixins | Mixin targets | Injections |");
		System.out.println("|---|---|---|---|---|---|---|---|---|");

		for (String arg : args) {
			ModSurvey survey = new ModSurvey();

			try (InputStream in = Files.newInputStream(Path.of(arg))) {
				survey.readJar(in);
			}

			System.out.printf("| %s | %d | %d | %d | %d | %d | %d | %d | %d |%n", Path.of(arg).getFileName(),
					survey.classes, survey.classesUsingMinecraft, survey.subclasses, survey.minecraftClasses.size(),
					survey.minecraftMembers.size(), survey.mixins, survey.mixinTargets.size(), survey.injections);
		}
	}

	private void readJar(InputStream in) throws IOException {
		ZipInputStream zip = new ZipInputStream(in);

		for (ZipEntry entry; (entry = zip.getNextEntry()) != null;) {
			if (entry.getName().endsWith(".jar")) {
				readJar(new ByteArrayInputStream(zip.readAllBytes()));
			} else if (entry.getName().endsWith(".class") && !entry.getName().startsWith("META-INF/")) {
				readClass(ClassFile.of().parse(zip.readAllBytes()));
			}
		}
	}

	private void readClass(ClassModel model) {
		classes++;
		boolean uses = false;

		for (PoolEntry entry : model.constantPool()) {
			if (entry instanceof ClassEntry c && isMinecraft(elementName(c.asInternalName()))) {
				minecraftClasses.add(elementName(c.asInternalName()));
				uses = true;
			} else if (entry instanceof MemberRefEntry m && isMinecraft(m.owner().asInternalName())) {
				minecraftMembers.add(m.owner().asInternalName() + "." + m.name() + m.type());
			}
		}

		if (uses) {
			classesUsingMinecraft++;
		}

		if (model.superclass().filter(c -> isMinecraft(c.asInternalName())).isPresent()) {
			subclasses++;
		}

		model.findAttribute(Attributes.runtimeInvisibleAnnotations()).ifPresent(a -> readMixin(a.annotations()));
		model.methods().forEach(method -> {
			// Injectors are RUNTIME annotations, @Overwrite is CLASS.
			method.findAttribute(Attributes.runtimeVisibleAnnotations()).ifPresent(a -> countInjections(a.annotations()));
			method.findAttribute(Attributes.runtimeInvisibleAnnotations())
					.ifPresent(a -> countInjections(a.annotations()));
		});
	}

	private void readMixin(List<Annotation> annotations) {
		for (Annotation annotation : annotations) {
			if (!annotation.className().equalsString("Lorg/spongepowered/asm/mixin/Mixin;")) {
				continue;
			}

			mixins++;
			annotation.elements().forEach(element -> {
				if (element.value() instanceof AnnotationValue.OfArray array) {
					for (AnnotationValue value : array.values()) {
						String name = switch (value) {
						case AnnotationValue.OfClass c -> c.className().stringValue().replaceAll("^L|;$", "");
						case AnnotationValue.OfString s -> s.stringValue().replace('.', '/');
						default -> "";
						};

						if (isMinecraft(name)) {
							mixinTargets.add(name);
						}
					}
				}
			});
		}
	}

	private void countInjections(List<Annotation> annotations) {
		for (Annotation annotation : annotations) {
			String name = annotation.className().stringValue();

			if (name.startsWith("Lorg/spongepowered/asm/mixin/injection/")
					|| name.equals("Lorg/spongepowered/asm/mixin/Overwrite;")
					|| name.startsWith("Lcom/llamalad7/mixinextras/injector/")) {
				injections++;
			}
		}
	}

	/** The class inside an array type, or the name itself. */
	private static String elementName(String name) {
		return name.startsWith("[") ? name.replaceAll("^\\[+L?|;$", "") : name;
	}

	private static boolean isMinecraft(String name) {
		return name.startsWith("net/minecraft/") || name.startsWith("com/mojang/blaze3d/");
	}
}
