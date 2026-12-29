@post @gcode
Feature: Extended Post-Processor Dialects, Formatting Controls, and Profile Portability
  As a CNC Machinist
  I want Carvera 3-axis and 4-axis post-processors, cutter compensation, coolant, canned drill cycles, line numbers, path blending, vertical-plane arcs, profile export and import, and machine limit checks to work as specified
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

  Scenario: Post-processing emits cutter compensation and vertical-plane lead-in arcs
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And wear-compensated 2D contour operations with XZ and YZ vertical lead-in arcs
    When I generate toolpaths for the setup
    And I post G-code for the setup with custom formatting controls
    Then posted G-code emits G41 and G42 cutter compensation with G40 cancel
    And posted G-code emits G18 and G19 vertical-plane arcs

  Scenario: Post-processing emits flood and mist coolant with simple, spot-dwell, and chip-break canned drill cycles
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a drilling operation with a twist-drill cutter
    And flood-cooled spot-dwell, simple, and mist-cooled chip-break drilling operations
    When I generate toolpaths for the setup
    And I post G-code for the setup with custom formatting controls
    Then posted G-code emits M8 flood, M7 mist, and M9 coolant-off
    And posted G-code emits G81, G82 dwell, G73 chip-break, and G80 cancel

  Scenario: Post-processing emits sequential line numbers and G64 path blending tolerance
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I generate toolpaths for the setup
    And I post G-code for the setup with custom formatting controls
    Then posted G-code emits sequential N10 and N20 line numbers
    And posted G-code emits G64 path blending tolerance

  Scenario: Post-processing rejects an unsupported extended work offset on a standard post-processor
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I generate toolpaths for the setup
    And I attempt to post G-code for the setup with an unsupported extended work offset
    Then G-code posting rejects with extended-wcs-unsupported error

  Scenario Outline: Custom <profile_kind> profile round-trips identically across export and import
    Given a built-in read-only <profile_kind> profile
    When I export and re-import the custom <profile_kind> profile
    Then the re-imported custom <profile_kind> profile matches its exported settings identically

    Examples:
      | profile_kind   |
      | machine        |
      | post-processor |

  Scenario Outline: Project validation reports machine limit diagnostics for <violation>
    Given a 3-axis machine project with a <violation> configuration
    When I validate the project
    Then project validation reports a <violation> diagnostic

    Examples:
      | violation                   |
      | spindle-rpm-exceeds-max     |
      | feedrate-exceeds-max        |
      | rotary-op-on-3-axis-machine |
      | zero-rotary-clearance       |
