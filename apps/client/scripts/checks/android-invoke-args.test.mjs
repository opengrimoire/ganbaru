import { describe, expect, it } from "vitest";
import { invokeArgFailures, kotlinClasses } from "./android-invoke-args.mjs";

const ANNOTATED_TREE = `
@InvokeArg
internal class UpdateArgs {
  lateinit var state: StateArgs
  var nonce: Long = 0
}

@InvokeArg
internal class StateArgs {
  lateinit var runId: String
  var phases: List<PhaseArgs> = listOf()
  var title: String? = null
}

@InvokeArg
internal class PhaseArgs {
  lateinit var id: String
}
`;

describe("kotlinClasses", () => {
  it("reads the annotation and the property types of each class", () => {
    expect(kotlinClasses(ANNOTATED_TREE)).toEqual([
      { name: "UpdateArgs", annotated: true, propertyTypes: ["StateArgs", "Long"] },
      { name: "StateArgs", annotated: true, propertyTypes: ["String", "List", "PhaseArgs", "String"] },
      { name: "PhaseArgs", annotated: true, propertyTypes: ["String"] },
    ]);
  });

  it("does not carry an annotation over an unrelated declaration", () => {
    const source = "@InvokeArg\nprivate const val LIMIT = 4\n\ninternal class Plain {\n  var count: Int = 0\n}\n";
    expect(kotlinClasses(source)).toEqual([{ name: "Plain", annotated: false, propertyTypes: ["Int"] }]);
  });

  it("reads an annotation on the same line as the class", () => {
    const source = "@InvokeArg internal class Inline {\n  var count: Int = 0\n}\n";
    expect(kotlinClasses(source)).toEqual([{ name: "Inline", annotated: true, propertyTypes: ["Int"] }]);
  });
});

describe("invokeArgFailures", () => {
  it("accepts a tree where every held class carries the annotation", () => {
    expect(invokeArgFailures(ANNOTATED_TREE, "plugin")).toEqual([]);
  });

  it("reports a class that an argument class holds directly", () => {
    const source = ANNOTATED_TREE.replace("@InvokeArg\ninternal class StateArgs", "internal class StateArgs");
    expect(invokeArgFailures(source, "plugin")).toEqual([
      "plugin: StateArgs, which UpdateArgs holds, must carry @InvokeArg",
    ]);
  });

  it("reports a class held inside a list of an unannotated class", () => {
    const source = ANNOTATED_TREE
      .replace("@InvokeArg\ninternal class StateArgs", "internal class StateArgs")
      .replace("@InvokeArg\ninternal class PhaseArgs", "internal class PhaseArgs");
    expect(invokeArgFailures(source, "plugin")).toEqual([
      "plugin: StateArgs, which UpdateArgs holds, must carry @InvokeArg",
      "plugin: PhaseArgs, which StateArgs holds, must carry @InvokeArg",
    ]);
  });

  it("ignores classes that no argument class reaches", () => {
    const source = `${ANNOTATED_TREE}\ninternal class Projection {\n  var copy: Copy = Copy()\n}\n\ninternal class Copy\n`;
    expect(invokeArgFailures(source, "plugin")).toEqual([]);
  });
});
