@project
Feature: Background Toolpath Generation, Selective Regeneration, Validation Diagnostics, Backplot Bindings, and Pure-2D Ordering
  As a CNC Machinist
  I want background toolpath generation to report progress and cancel without corrupting cached results, unaffected operations to reuse prior toolpaths when unrelated edits occur, validation to catch each invalid project configuration explicitly, standalone backplot to bind explicit stock and tool libraries, and pure-2D projects to reorder sketches and operations
  So that larger machining projects stay responsive and safe to validate and manage

  Scenario: Running background multi-operation toolpath generation reports staged progress and completes all operations
    Given a pocketed-plate 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    And a 2d-pocket operation with a flat-endmill cutter
    When I start background toolpath generation for the setup
    Then background toolpath generation reports staged progress and completes with valid toolpaths for every operation

  Scenario: Cancelling an in-flight background toolpath generation settles idle and preserves cached state
    Given a circular-dome 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-adaptive operation with a flat-endmill cutter
    And a 3d-parallel operation with a ball-nose cutter
    When I start and cancel background toolpath generation for the setup
    Then background toolpath generation settles idle without leaving operations in Generating or Error state and preserves pre-existing cached toolpaths

  Scenario: Editing cutting parameters on the second operation reuses the first operation's cached toolpath
    Given a pocketed-plate 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    And a 2d-pocket operation with a flat-endmill cutter
    And toolpaths have been generated for the setup
    When I edit cutting parameters on the second operation only
    And I generate toolpaths for the setup
    Then editing the second operation reuses the first operation's generated toolpath while regenerating only the second operation

  Scenario: Linking a shared keep-out region invalidates and regenerates affected setup operations
    Given a pocketed-plate 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    And a 2d-pocket operation with a flat-endmill cutter
    And toolpaths have been generated for the setup
    When I link a shared keep-out region to the setup operations and regenerate toolpaths
    Then linking the keep-out region invalidates prior hashes and regenerates Clean non-empty toolpaths for every affected operation

  Scenario Outline: Project validation catches a <fault> configuration with a hard error
    Given a project with the invalid <fault> configuration
    When I validate the project
    Then project validation reports a <fault> error

    Examples:
      | fault                       |
      | missing-tool-reference      |
      | zero-spindle-speed          |
      | excluded-target-body        |
      | rotary-op-on-3-axis-machine |

  Scenario Outline: Binding <stock_shape> stock and a project tool library to standalone backplot resolves exact stock dimensions and tool diameter
    Given an external G-code file containing a valid multi-pass cutting program
    And the external G-code file is open in standalone backplot mode
    When I bind <stock_shape> stock and a project tool library to the standalone backplot session
    Then standalone backplot resolves <stock_shape> stock with ExplicitSpec dimensions and ToolLibrary cutter diameter

    Examples:
      | stock_shape       |
      | explicit-box      |
      | explicit-cylinder |

  Scenario: Reordering sketches and operations in a pure-2D sheet project updates sequences with zero validation errors
    Given a pure-2D sheet project populated with multiple sketches and operations
    When I reorder sketches and operations in the project
    And I validate the project
    Then the reordered sketches and operations appear in the updated sequence
    And project validation reports zero-errors

  Scenario: Exporting all setups in a multi-setup project writes per-setup non-empty G-code files
    Given a multi-setup project with generated part dimensions ready for batch export
    When I export G-code for every setup in the project to an output directory
    Then every setup exports a non-empty G-code file containing G0 or G1 motion with file count at least setup count

  Scenario: Standalone backplot emits travel, spindle, and feedrate warnings against a configured machine profile
    Given an external G-code program exceeding machine travel, spindle, and feedrate limits
    When I verify the over-limit G-code program against a configured machine profile in standalone backplot mode
    Then standalone backplot reports travel, spindle speed, and feedrate machine limit warnings

  Scenario: Standalone backplot auto-fits cylindrical rotary stock for a 4th-axis rotary program
    Given an external 4th-axis rotary G-code program
    When I verify the rotary G-code program against a configured machine profile in standalone backplot mode
    Then standalone backplot auto-fits X-axis cylindrical stock for the detected A rotary axis

  Scenario: Promoting a local keep-out region to shared links the shared region on the operation
    Given a 3-axis project with a local operation keep-out and a populated modular fixture plate
    When I promote the local keep-out to a shared region
    And I validate the project
    Then the project contains the promoted shared keep-out region
    And the operation links the promoted shared keep-out region
    And project validation reports zero-errors

  Scenario: Detaching a linked shared keep-out region back to local restores local selections
    Given a 3-axis project with a shared keep-out linked to an operation
    When I detach the shared keep-out back to local selections
    And I validate the project
    Then the operation restores independent local keep-out selections
    And the detached shared keep-out ID is no longer linked on the operation
    And project validation reports zero-errors

  Scenario: Updating dowel pin protrusion and clamp yaw on a modular fixture plate preserves project validity
    Given a 3-axis project with a local operation keep-out and a populated modular fixture plate
    When I update dowel pin protrusion and clamp yaw on the modular fixture plate
    And I validate the project
    Then the modular fixture plate reflects the updated datum pin protrusion
    And the modular fixture plate reflects the rotated clamp yaw
    And project validation reports zero-errors

  Scenario: Removing a stop pin from a modular fixture plate preserves project validity
    Given a 3-axis project with a local operation keep-out and a populated modular fixture plate
    When I remove the stop pin from the modular fixture plate
    And I validate the project
    Then the removed stop pin is absent from the modular fixture plate
    And project validation reports zero-errors

  Scenario: Background toolpath generation resolves rest-machining waves and multi-setup stock carryover
    Given a two-setup pocketed plate project with an upstream roughing op, a rest-machining op, and a carryover second setup
    When I start background toolpath generation for all setups in the project
    Then background toolpath generation settles idle with Clean non-empty cached toolpaths across both roughing-rest and carryover setups

  Scenario Outline: Project validation flags an invalid <fixture_fault> configuration with <severity> diagnostic
    Given a project with an invalid <fixture_fault> configuration
    When I validate the project
    Then project validation reports a <severity> diagnostic for <fixture_fault>

    Examples:
      | fixture_fault             | severity |
      | invalid-v-block           | error    |
      | invalid-parallels         | error    |
      | invalid-1-2-3-block       | error    |
      | missing-imported-fixture  | error    |
      | negative-shared-keepout   | error    |
      | unregistered-sketch-asset | warning  |

  Scenario: Packing and unpacking a mesh project with a fixture model and SVG sketch asset preserves all assets
    Given a mesh-backed project with an imported fixture model and an imported SVG sketch asset on disk
    When I pack and unpack the self-contained project bundle
    Then the unpacked mesh project preserves the Y-up-to-Z-up part model, Fixture role model, and SVG sketch source asset
