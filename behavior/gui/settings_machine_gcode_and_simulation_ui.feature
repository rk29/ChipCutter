@gui @panels @simulation
Feature: Application Settings, Machine Manager, G-Code Preview, and Simulation UI Controls
  As a CNC Machinist
  I want to configure preferences, customize CNC machine profiles, verify split-by-tool G-code safety gates, control simulation playback, and inspect shaded 3D heatmaps
  So that every machine setting, post-processor check, and visual simulation review behaves predictably before I cut metal

  Scenario Outline: Configuring the <group> Application Settings section updates desktop preferences
    Given an open desktop workspace
    When I configure the <group> section in Application Settings
    Then Application Settings stays within 1 px drift across 10 frames and applies the <group> preferences

    Examples:
      | group                  |
      | general-and-viewport   |
      | simulation-and-machine |
      | mcp-server             |

  Scenario: Cloning a custom profile in Machine Manager increments machine count
    Given an open desktop workspace
    When I clone a built-in machine profile in Machine Manager
    Then Machine Manager stays within 1 px drift across 10 frames
    And the Machine Manager search filter matches Carvera
    And the Machine Manager machine count increases by 1 with the cloned profile selected

  Scenario: Editing and applying a custom machine profile in Machine Manager updates the active machine
    Given an open desktop workspace
    And a custom machine profile has been cloned in Machine Manager
    When I edit and apply the custom machine profile across all 3 Machine Manager tabs
    Then all 3 Machine Manager editor tabs render the edited custom machine
    And the cloned custom machine is applied as the active project machine

  Scenario: Deleting a custom machine profile in Machine Manager removes it
    Given an open desktop workspace
    And a custom machine profile has been cloned in Machine Manager
    When I click Delete Custom in Machine Manager
    Then the Machine Manager machine count decreases by 1
    And the cloned custom machine is absent from the Machine Manager list

  Scenario: Inspecting split-by-tool G-code tabs, Post Inspector, post profile switch, and backplot viewer
    Given an open desktop workspace
    When I inspect split-by-tool G-code tabs, switch post profiles, and open the backplot G-code viewer
    Then G-Code Preview renders split files and opens the Post Inspector
    And G-Code Preview switches to the new profile and renders backplot lines with 0 exotic glyphs

  Scenario: Triggering G-Code Preview export safety gates enforces unverified and critical-crash confirmations
    Given an open desktop workspace
    When I trigger the unverified and critical-crash G-Code Preview export safety gates
    Then both G-Code Preview safety-gate modals stay within 1 px drift across 10 frames with 0 exotic glyphs

  Scenario: Jumping to the simulation timeline end moves playback time to total duration
    Given an open desktop workspace
    And the workspace contains generated toolpaths and completed stock simulation results
    When I click End on the Simulation timeline
    Then the simulation timeline time equals the total duration with 0 exotic glyphs

  Scenario: Stepping forward with ArrowRight advances simulation timeline time
    Given an open desktop workspace
    And the workspace contains generated toolpaths and completed stock simulation results
    When I press ArrowRight in the Simulation timeline
    Then the simulation timeline time advances past 0 seconds

  Scenario: Stepping backward with ArrowLeft moves simulation timeline time backward
    Given an open desktop workspace
    And the workspace contains generated toolpaths and completed stock simulation results
    And the simulation timeline has stepped forward with ArrowRight
    When I press ArrowLeft in the Simulation timeline
    Then the simulation timeline time moves back to or before the stepped time

  Scenario: Jumping to Next Op and Next Tool advances simulation timeline time
    Given an open desktop workspace
    And the workspace contains generated toolpaths and completed stock simulation results
    When I click Next Op and Next Tool on the Simulation timeline
    Then the simulation timeline advances to a positive operation timestamp

  Scenario: Clicking Play on the Simulation timeline advances playback while running
    Given an open desktop workspace
    And the workspace contains generated toolpaths and completed stock simulation results
    When I click Play on the Simulation timeline
    Then simulation playback is currently running at a positive timestamp

  Scenario: Clicking Pause on a running Simulation timeline stops playback
    Given an open desktop workspace
    And the workspace contains generated toolpaths and completed stock simulation results
    And simulation playback is running on the Simulation timeline
    When I click Pause on the Simulation timeline
    Then simulation playback is currently paused at a positive timestamp

  Scenario: Switching Simulation scrubbing to Distance enables distance-based scrubbing
    Given an open desktop workspace
    And the workspace contains generated toolpaths and completed stock simulation results
    When I click Dist on the Simulation timeline
    Then distance-based simulation scrubbing is currently enabled

  Scenario: Switching Simulation scrubbing to Time disables distance-based scrubbing
    Given an open desktop workspace
    And the workspace contains generated toolpaths and completed stock simulation results
    And distance-based simulation scrubbing is enabled
    When I click Time on the Simulation timeline
    Then distance-based simulation scrubbing is currently disabled

  Scenario: Resetting Simulation verification tolerances restores default gouge tolerance
    Given an open desktop workspace
    And the workspace contains generated toolpaths and completed stock simulation results
    And the Simulation gouge tolerance has been customized
    When I click Reset Defaults in Simulation Verification Tolerances
    Then the Simulation gouge tolerance equals the default value

  Scenario: Inspecting Simulation metrology and multi-setup summary cards renders diagnostics
    Given an open desktop workspace
    And the workspace contains generated toolpaths and completed stock simulation results
    When I inspect Simulation metrology, finish, and multi-setup summary cards
    Then Simulation metrology and finish cards render with 0 exotic glyphs
    And the multi-setup summary card renders in the Simulation panel

  Scenario Outline: Switching the simulation stock display to <mode> renders the shaded heatmap and legend
    Given an open desktop workspace
    And the workspace contains generated toolpaths and completed stock simulation results
    When I switch the simulation stock display to <mode> and capture the 3D viewport
    Then the <mode> stock view renders a non-empty legend and non-blank shaded pixels distinct from the baseline

    Examples:
      | mode            |
      | error-deviation |
      | cutting-speed   |
      | surface-finish  |

  Scenario: Capturing extended 3D viewport snapshots renders daylight, fixture-plate, rotary, and gizmo overlays
    Given an open desktop workspace
    When I capture offscreen 3D viewport snapshots for daylight ghost-part, fixture-plate grid, and rotary and gizmo overlays
    Then every extended 3D viewport snapshot renders non-blank shaded pixels distinct from the baseline with pin and snap overlays
