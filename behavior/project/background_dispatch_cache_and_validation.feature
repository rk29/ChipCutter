@project
Feature: Background Toolpath Generation, Selective Regeneration, Validation Diagnostics, Backplot Bindings, and Pure-2D Ordering
  As a CNC Machinist
  I want background toolpath generation to report progress and cancel cleanly, unaffected operations to reuse prior toolpaths when unrelated edits occur, validation to catch each invalid project configuration explicitly, standalone backplot to bind explicit stock and tool libraries, and pure-2D projects to reorder sketches and operations reliably
  So that larger machining projects stay responsive, accurate, and safe to validate and manage

  Scenario: Running background multi-operation toolpath generation reports staged progress and completes all operations cleanly
    Given a pocketed-plate 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    And a 2d-pocket operation with a flat-endmill cutter
    When I start background toolpath generation for the setup
    Then background toolpath generation reports staged progress and completes with valid toolpaths for every operation

  Scenario: Cancelling an in-flight background toolpath generation stops cleanly without corrupting setup state
    Given a circular-dome 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-adaptive operation with a flat-endmill cutter
    And a 3d-parallel operation with a ball-nose cutter
    When I start and cancel background toolpath generation for the setup
    Then background toolpath generation stops cleanly without leaving partial or corrupt toolpath results

  Scenario: Editing one operation or keep-out regenerates only affected operations while reusing unchanged toolpaths
    Given a pocketed-plate 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    And a 2d-pocket operation with a flat-endmill cutter
    When I generate toolpaths for the setup
    And I edit cutting parameters on the second operation only
    And I generate toolpaths for the setup
    And I add a keep-out region affecting the setup and regenerate toolpaths
    Then editing the second operation reuses the first operation's generated toolpath while regenerating only the second operation
    And adding a keep-out region regenerates the affected setup operations cleanly

  Scenario: Project validation catches missing tool references, zero spindle speed, excluded target bodies, and rotary operations on a 3-axis machine
    Given projects with invalid configurations covering missing-tool-reference, zero-spindle-speed, excluded-target-body, and rotary-op-on-3-axis-machine
    When I validate each invalid project configuration
    Then project validation reports a clear missing-tool-reference error
    And project validation reports a clear zero-spindle-speed error
    And project validation reports a clear excluded-target-body error
    And project validation reports a clear rotary-op-on-3-axis-machine error

  Scenario: Binding explicit box and cylindrical stock and a tool library to standalone backplot persists and resolves accurately
    Given an external G-code file containing a valid multi-pass cutting program
    When I open the external G-code file in standalone backplot mode
    And I bind explicit box stock, cylindrical stock, and a project tool library to the standalone backplot session
    Then standalone backplot resolves the bound stock dimensions and assigned cutting tools accurately

  Scenario: Creating a pure-2D sheet project and reordering sketches and operations preserves project integrity
    Given a new pure-2D sheet project with generated board dimensions
    When I add multiple sketches and operations and reorder them in the project
    And I validate the project
    Then the reordered sketches and operations appear in the updated sequence
    And project validation reports zero-errors

  Scenario: Exporting all setups in a multi-setup project writes per-setup G-code programs cleanly
    Given a multi-setup project with generated part dimensions ready for batch export
    When I export G-code for every setup in the project to an output directory
    Then every setup exports a valid non-empty G-code program file cleanly

  Scenario: Standalone backplot warns on machine travel, spindle, and feedrate violations and auto-fits rotary bar stock
    Given external G-code programs exceeding machine travel, spindle, and feedrate limits and a 4th-axis rotary program
    When I verify the external G-code programs against a configured machine profile in standalone backplot mode
    Then standalone backplot reports machine travel, spindle speed, and feedrate limit warnings and auto-fits cylindrical rotary stock

  Scenario: Promoting and detaching reusable keep-out regions and updating or removing fixture-plate hardware preserves project integrity
    Given a 3-axis project with a local operation keep-out and a populated modular fixture plate
    When I promote the local keep-out to a shared region, detach it back to local, and update and remove fixture-plate hardware
    And I validate the project
    Then the keep-out promotion, detachment, and fixture-plate hardware edits update the project cleanly
    And project validation reports zero-errors

  Scenario: Background toolpath generation resolves rest-machining waves and multi-setup stock carryover cleanly
    Given a two-setup pocketed plate project with an upstream roughing op, a rest-machining op, and a carryover second setup
    When I start background toolpath generation for all setups in the project
    Then background toolpath generation completes both setups including rest machining and stock carryover cleanly

  Scenario: Project validation flags invalid V-block, parallels, 1-2-3 block, imported fixture, and shared keep-out configurations cleanly
    Given a project with invalid V-block, parallels, 1-2-3 setup block, imported fixture, shared keep-out, and sketch source asset configurations
    When I validate the project
    Then project validation reports clear errors and warnings for every invalid fixture and asset configuration

  Scenario: Creating a mesh project with an imported fixture model and SVG sketch asset round-trips cleanly through a project bundle
    Given a mesh-backed project with an imported fixture model and an imported SVG sketch asset on disk
    When I pack and unpack the self-contained project bundle
    Then the unpacked mesh project preserves its transformed model, fixture model, and SVG sketch asset cleanly
