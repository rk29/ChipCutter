@post @gcode
Feature: Extended Post-Processor Dialects, Formatting Controls, and Profile Portability
  As a CNC Machinist
  I want Carvera 3-axis and 4-axis post-processors, cutter compensation, coolant, canned drill cycles, line numbers, path blending, vertical-plane arcs, profile export and import, and machine limit checks to work reliably
  So that posted G-code matches my controller capabilities and custom machine or post profiles stay portable and safe

  @ignore
  Scenario: Carvera 3-axis and 4-axis post-processors emit valid headers and unwind the rotary axis safely before retracting
    Given a rotary-shaft 3D model
    And a 4-axis-rotary setup with cylindrical stock
    And a rotary-4-axis-sim operation with a ball-nose cutter
    And the operation uses carvera-rotary-unwind-post
    When I post G-code for each configured post-processor
    Then posted carvera G-code emits valid 3-axis program headers and safe machine home retracts
    And posted carvera-4-axis G-code unwinds the rotary axis safely before retracting

  @ignore
  Scenario: Post-processing emits cutter compensation, coolant, canned drill cycles with dwell, line numbers, path blending, and vertical-plane arcs while rejecting unsupported extended work offsets
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a drilling operation with a twist-drill cutter
    And the operation uses post-comp-coolant-cycles-blend-and-arcs
    When I post G-code for each configured post-processor
    And I attempt to post G-code for the setup with an unsupported extended work offset
    Then posted G-code emits cutter compensation, flood and mist coolant, spot and chip-break canned cycles with dwell, line numbers, path blending, and vertical-plane arcs
    And G-code posting rejects the extended-wcs-unsupported with a clear error

  @ignore
  Scenario: Custom machine and post-processor profiles round-trip across export and import while machine limit validation flags invalid spindle, feedrate, and rotary settings
    Given a built-in read-only machine profile
    And a built-in read-only post-processor profile
    When I export and re-import the custom machine profile
    And I export and re-import the custom post-processor profile
    And I validate operations exceeding spindle speed, feedrate, and rotary-axis machine limits
    Then the re-imported custom machine and post-processor profiles match their exported settings identically
    And project validation reports validation-error
