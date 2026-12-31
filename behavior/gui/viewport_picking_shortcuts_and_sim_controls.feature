@gui @viewport @shortcuts @simulation
Feature: Interactive Viewport Picking Modes, Global Keyboard Shortcuts, Escape Cascade, and Simulation Controls
  As a CNC Machinist
  I want inspector pick buttons and 3D viewport clicks to configure stock alignment, WCS axes, sketch hosts, keep-outs, and holding tabs, global keyboard shortcuts and the Escape cascade to respond predictably, and simulation display toggles and transport controls to update the viewport with stable layout
  So that interactive desktop CAM authoring and simulation review work reliably through real UI widgets

  Scenario Outline: Interactive viewport picking mode <mode> activates from the inspector and applies a viewport click
    Given an open desktop workspace with a 3D machined plate and active CAM setup
    When I drive interactive viewport picking mode <mode> through rendered widgets
    Then interactive viewport picking mode <mode> updates workspace state with 0 exotic glyphs

    Examples:
      | mode                      |
      | stock-align-face          |
      | stock-align-edge          |
      | wcs-z-axis                |
      | wcs-origin-feature        |
      | sketch-host-face          |
      | keepout-face-toggle       |
      | holding-tab-anchor        |
      | empty-viewport-miss-click |

  Scenario Outline: Global keyboard shortcut <shortcut> dispatches the expected desktop workspace transition
    Given an open desktop workspace prepared for global shortcut <shortcut>
    When I press global desktop keyboard shortcut <shortcut>
    Then global desktop keyboard shortcut <shortcut> produces the expected workspace state

    Examples:
      | shortcut                   |
      | ctrl-k-palette             |
      | ctrl-comma-settings        |
      | f1-cheatsheet              |
      | question-welcome-cheatsheet|
      | ctrl-t-new-tab             |
      | ctrl-w-close-tab           |
      | ctrl-tab-cycle-tabs        |
      | ctrl-g-generate-dirty      |

  Scenario Outline: Viewport hotkey <hotkey> toggles camera, measurement, or transform gizmo state
    Given an open desktop workspace with a 3D machined plate and active CAM setup
    When I press viewport hotkey <hotkey>
    Then viewport hotkey <hotkey> updates camera or viewport interaction state

    Examples:
      | hotkey                |
      | key-m-measure         |
      | key-p-projection      |
      | key-f-fit-scene       |
      | key-g-translate-gizmo |
      | key-r-rotate-gizmo    |

  Scenario Outline: Pressing Escape cancels <layer> in the desktop Escape cascade
    Given an open desktop workspace with Escape cascade layer <layer> active
    When I press Escape to unwind the desktop cascade
    Then Escape unwinds the <layer> cascade layer to the expected mode

    Examples:
      | layer              |
      | sketch-rubberband  |
      | active-pick-mode   |
      | gizmo-active-drag  |
      | gizmo-enabled      |

  Scenario: Global Ctrl+Shift+Z keyboard shortcut redoes an undone workspace edit
    Given an open desktop workspace with an undone operation addition
    When I invoke redo via Ctrl+Shift+Z
    Then the workspace operation count reflects the re-applied edit

  Scenario Outline: Simulation panel display toggle <toggle> updates viewport simulation visibility with stable layout
    Given an open desktop workspace with completed simulation results for display toggles
    When I click simulation display toggle <toggle> in the Simulation panel
    Then simulation display toggle <toggle> updates simulation panel visibility with 0 exotic glyphs

    Examples:
      | toggle               |
      | show-simulation      |
      | remaining-stock      |
      | stock-by-operation   |
      | stock-surface-finish |
      | show-cutter-assembly |
      | trail-up-to-cutter   |

  Scenario: Simulation panel speed selector and collision jump controls respond to real widget clicks
    Given an open desktop workspace with a simulated rapid-collision diagnostic
    When I click the simulation speed selector and collision jump controls in the Simulation panel
    Then the simulation speed multiplier updates with 0 exotic glyphs
    And playback jumps to the collision timestamp
