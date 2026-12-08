@post @safety @gcode
Feature: Post-Processor Safety and Built-In Profile Guards
  As a CNC Machinist
  I want built-in post-processor profiles to stay read-only and G-code posting and command-line builds to reject unsafe inputs or simulated crashes
  So that corrupted profiles, empty jobs, or unverified crashes never reach my CNC machine

  Scenario: Built-in post-processor profiles reject direct modification or deletion while cloning to a custom profile succeeds
    Given a built-in read-only post-processor profile
    When I attempt to modify, delete, or overwrite the built-in profile
    And I clone the built-in profile to a custom profile and update its settings
    And I delete the custom post-processor profile
    Then direct modification, deletion, and overwriting of the built-in profile are rejected
    And the cloned custom profile persists its updated settings
    And the deleted custom post-processor profile is no longer listed

  Scenario: G-code posting rejects an empty setup or unsafe injected control characters with a clear error
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    And the operation uses empty-setup-and-unsafe-post-pair
    When I attempt to post G-code for the setup
    Then G-code posting rejects the empty-setup with a clear error
    And G-code posting rejects the unsafe-control-characters with a clear error

  Scenario: Command-line build blocks G-code export when pre-post stock simulation detects a critical crash
    Given a prismatic-block 3D model
    And a 3-axis setup with exact-model-box stock
    And a facing operation with a flat-endmill cutter
    And a configured over-tolerance-part-gouge fault
    When I run command-line build for the project
    Then the command-line build fails and writes no G-code files to the output directory
