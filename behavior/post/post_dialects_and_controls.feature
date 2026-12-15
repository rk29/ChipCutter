@post @gcode
Feature: Extended Post-Processor Dialects, Formatting Controls, and Profile Portability
  As a CNC Machinist
  I want Carvera 3-axis and 4-axis post-processors, cutter compensation, coolant, canned drill cycles, line numbers, path blending, vertical-plane arcs, profile export and import, and machine limit checks to work reliably
  So that posted G-code matches my controller capabilities and custom machine or post profiles stay portable and safe

  Scenario: Carvera 3-axis post-processor emits valid headers and safe machine home retracts
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    And the setup uses the carvera post-processor profile
    When I generate toolpaths for the setup
    And I post G-code for the setup
    Then posted carvera G-code emits valid 3-axis program headers and safe machine home retracts

  Scenario: Carvera 4-axis post-processor restores feed mode and unwinds safely in continuous rotary mode
    Given a rotary-shaft 3D model
    And a 4-axis-rotary setup with cylindrical stock
    And a rotary-4-axis-sim operation with a ball-nose cutter
    And the setup uses the carvera-4-axis post-processor profile with continuous rotary unwind
    When I generate toolpaths for the setup
    And I post G-code for the setup
    Then posted carvera-4-axis G-code satisfies continuous rotary unwind rules

  Scenario: Carvera 4-axis post-processor bounds rotary angles in modulo-0-to-360 unwind mode
    Given a rotary-shaft 3D model
    And a 4-axis-rotary setup with cylindrical stock
    And a rotary-4-axis-sim operation with a ball-nose cutter
    And the setup uses the carvera-4-axis post-processor profile with modulo-0-to-360 rotary unwind
    When I generate toolpaths for the setup
    And I post G-code for the setup
    Then posted carvera-4-axis G-code satisfies modulo-0-to-360 rotary unwind rules

  Scenario: Carvera 4-axis post-processor emits valid rotary moves in wrap-shortest-path unwind mode
    Given a rotary-shaft 3D model
    And a 4-axis-rotary setup with cylindrical stock
    And a rotary-4-axis-sim operation with a ball-nose cutter
    And the setup uses the carvera-4-axis post-processor profile with wrap-shortest-path rotary unwind
    When I generate toolpaths for the setup
    And I post G-code for the setup
    Then posted carvera-4-axis G-code satisfies wrap-shortest-path rotary unwind rules

  Scenario: Post-processing emits cutter compensation, coolant, canned drill cycles with dwell, line numbers, path blending, and vertical-plane arcs while rejecting unsupported extended work offsets
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a drilling operation with a twist-drill cutter
    And the setup includes flood and mist canned cycles paired with wear-compensated vertical-arc contour operations
    When I generate toolpaths for the setup
    And I post G-code for the setup with custom formatting controls
    And I attempt to post G-code for the setup with an unsupported extended work offset
    Then posted G-code emits cutter compensation, flood and mist coolant, spot and chip-break canned cycles with dwell, line numbers, path blending, and vertical-plane arcs
    And G-code posting rejects the extended-wcs-unsupported with a clear error

  Scenario: Custom machine and post-processor profiles round-trip identically across export and import
    Given a built-in read-only machine profile
    And a built-in read-only post-processor profile
    When I export and re-import the custom machine profile
    And I export and re-import the custom post-processor profile
    Then the re-imported custom machine and post-processor profiles match their exported settings identically

  Scenario: Project validation flags operations exceeding 3-axis machine spindle, feedrate, and rotary limits
    Given a 3-axis machine project with operations exceeding spindle, feedrate, and rotary limits
    When I validate the project
    Then project validation reports validation-error
